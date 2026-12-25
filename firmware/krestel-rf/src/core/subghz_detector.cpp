#include "krestel/subghz_detector.h"

#include <cstring>

namespace krestel {

const char* to_string(Modulation m) {
  switch (m) {
    case Modulation::Ook: return "ook";
    case Modulation::Ask: return "ask";
    case Modulation::Fsk: return "fsk";
    case Modulation::Unknown: break;
  }
  return "unknown";
}

uint32_t subghz_timing_fingerprint(const uint16_t* pulse_us, size_t count) {
  if (pulse_us == nullptr || count == 0) return 0;
  // FNV-1a over pulse widths quantized to 50 us buckets (tolerant of jitter).
  uint32_t h = 2166136261u;
  for (size_t i = 0; i < count; ++i) {
    uint32_t q = (static_cast<uint32_t>(pulse_us[i]) + 25u) / 50u;
    if (q > 255u) q = 255u;
    h ^= q;
    h *= 16777619u;
  }
  h ^= static_cast<uint32_t>(count & 0xFF);
  h *= 16777619u;
  return h == 0 ? 1u : h;
}

static float median_lower_half(const float* v, uint8_t n) {
  // Insertion sort copy; median of the lower half approximates the quiet level
  // and ignores bursts occupying up to ~50% of the window.
  float tmp[SubGhzDetector::kFloorWindow];
  for (uint8_t i = 0; i < n; ++i) tmp[i] = v[i];
  for (uint8_t i = 1; i < n; ++i) {
    float x = tmp[i];
    int j = i - 1;
    while (j >= 0 && tmp[j] > x) {
      tmp[j + 1] = tmp[j];
      --j;
    }
    tmp[j + 1] = x;
  }
  const uint8_t half = n > 1 ? static_cast<uint8_t>((n + 1) / 2) : 1;
  return tmp[half / 2];
}

SubGhzDetector::SubGhzDetector(const SubGhzConfig& cfg, const char* session_id) : cfg_(cfg) {
  session_.set(session_id);
  std::memset(bands_, 0, sizeof(bands_));
  for (auto& b : bands_) b.floor_dbm = -120.0f;
}

void SubGhzDetector::set_session(const char* s) { session_.set(s); }
void SubGhzDetector::set_wall_time(const char* w) { wall_ = w; }

float SubGhzDetector::noise_floor_dbm(uint8_t band) const {
  return band < kSubGhzBandCount ? bands_[band].floor_dbm : 0.0f;
}

bool SubGhzDetector::baseline_ready(uint8_t band) const {
  return band < kSubGhzBandCount && bands_[band].samples_seen >= cfg_.baseline_min_samples;
}

void SubGhzDetector::start(uint64_t now_ms, EventSink& sink) {
  started_ = true;
  current_band_ = 0;
  requested_band_ = 0;
  retune_pending_ = false;
  dwell_start_ms_ = now_ms;
  cycle_start_ms_ = now_ms;
  cycle_ = 0;
  emit_status(now_ms, 0, "subghz_sweep_start",
              "sequential sweep started; one CC1101 observes one frequency at a time", sink);
}

void SubGhzDetector::recompute_floor(BandState& b) {
  if (b.window_count == 0) return;
  b.floor_dbm = median_lower_half(b.window, b.window_count);
}

void SubGhzDetector::update_floor(BandState& b, float rssi) {
  b.window[b.window_pos] = rssi;
  b.window_pos = static_cast<uint8_t>((b.window_pos + 1) % kFloorWindow);
  if (b.window_count < kFloorWindow) ++b.window_count;
  if (b.samples_seen < 0xFFFFFFFFu) ++b.samples_seen;
  recompute_floor(b);
}

uint8_t SubGhzDetector::count_repeats(BandState& b, uint32_t fp, uint64_t now_ms) {
  if (fp == 0) return 1;
  uint8_t n = 1;  // include current burst
  for (const auto& r : b.recent) {
    if (r.used && r.fingerprint == fp && now_ms >= r.end_ms &&
        now_ms - r.end_ms <= cfg_.repeat_window_ms) {
      ++n;
    }
  }
  return n;
}

void SubGhzDetector::remember(BandState& b, uint32_t fp, uint64_t now_ms) {
  RecentBurst& r = b.recent[b.recent_pos];
  r.fingerprint = fp;
  r.end_ms = now_ms;
  r.used = fp != 0;
  b.recent_pos = static_cast<uint8_t>((b.recent_pos + 1) % kRecentBursts);
}

void SubGhzDetector::fill_context(SensorEvent& ev, uint8_t band) const {
  ev.radio.radio.set("subghz");
  ev.radio.has_frequency = true;
  ev.radio.frequency_mhz = kSubGhzFreqMhz[band];
  ev.radio.has_band = true;
  ev.radio.band.set(kSubGhzBandName[band]);
}

void SubGhzDetector::emit_status(uint64_t now_ms, uint8_t band, const char* type,
                                 const char* reason, EventSink& sink) {
  SensorEvent ev;
  ev.init(kSensorCc1101, session_.c_str(), now_ms, wall_, EventKind::Status);
  fill_context(ev, band);
  ev.classification.event_type.set(type);
  ev.classification.urgency = Urgency::Green;
  ev.classification.basis = EvidenceBasis::Observed;
  ev.classification.add_reason(reason);
  ev.set_bool("sequential_sweep", true);
  ev.set_bool("simultaneous_reception", false);
  ev.confidence = Confidence::High;
  sink.emit(ev);
}

void SubGhzDetector::on_rssi(uint64_t now_ms, float rssi_dbm, Modulation mod, uint32_t fingerprint,
                             EventSink& sink) {
  if (!started_ || retune_pending_) return;  // not observing during retune
  const uint8_t band = current_band_;
  BandState& b = bands_[band];

  ++b.dwell_samples;
  if (b.dwell_samples == 1 || rssi_dbm > b.dwell_peak_dbm) b.dwell_peak_dbm = rssi_dbm;

  if (!b.in_burst) {
    if (baseline_ready(band) && rssi_dbm >= b.floor_dbm + cfg_.elevation_on_db) {
      b.in_burst = true;
      b.burst_start_ms = now_ms;
      b.burst_peak_dbm = rssi_dbm;
      b.burst_fp = fingerprint;
      b.burst_mod = mod;
      ++b.dwell_above;
      return;  // burst samples do not feed the noise floor
    }
    update_floor(b, rssi_dbm);
    return;
  }

  // In burst
  if (rssi_dbm > b.burst_peak_dbm) b.burst_peak_dbm = rssi_dbm;
  if (b.burst_fp == 0 && fingerprint != 0) b.burst_fp = fingerprint;
  if (b.burst_mod == Modulation::Unknown) b.burst_mod = mod;
  if (rssi_dbm >= b.floor_dbm + cfg_.elevation_off_db &&
      now_ms - b.burst_start_ms < cfg_.max_burst_ms) {
    ++b.dwell_above;
    return;
  }
  ++b.dwell_above;
  end_burst(band, now_ms, sink);
}

void SubGhzDetector::end_burst(uint8_t band, uint64_t now_ms, EventSink& sink) {
  BandState& b = bands_[band];
  b.in_burst = false;
  const uint64_t dur = now_ms - b.burst_start_ms;
  if (dur < cfg_.min_burst_ms) return;
  ++bursts_total_;
  ++b.dwell_bursts;

  const float delta = b.burst_peak_dbm - b.floor_dbm;
  const uint8_t repeats = count_repeats(b, b.burst_fp, now_ms);
  remember(b, b.burst_fp, now_ms);
  const bool consumer_band = band == Band433;
  const bool repeated = repeats >= cfg_.repeated_pattern_min;
  const bool ook_ask = b.burst_mod == Modulation::Ook || b.burst_mod == Modulation::Ask;

  SensorEvent ev;
  ev.init(kSensorCc1101, session_.c_str(), now_ms, wall_, EventKind::Observation);
  fill_context(ev, band);
  ev.set_float("rssi_peak_dbm", b.burst_peak_dbm, 1);
  ev.set_float("noise_floor_dbm", b.floor_dbm, 1);
  ev.set_float("elevation_db", delta, 1);
  ev.set_uint("burst_ms", dur);
  ev.set_uint("repeats_in_window", repeats);
  ev.set_uint("repeat_window_ms", cfg_.repeat_window_ms);
  ev.set_str("modulation", to_string(b.burst_mod));
  if (b.burst_fp != 0) {
    ev.set_uint("timing_fingerprint", b.burst_fp);
  } else {
    ev.set_null("timing_fingerprint");
  }
  ev.set_uint("dwell_bursts", b.dwell_bursts);

  Classification& c = ev.classification;
  c.basis = EvidenceBasis::Observed;
  c.urgency = Urgency::Yellow;
  ev.confidence = Confidence::Low;

  if (dur >= cfg_.max_burst_ms) {
    c.event_type.set("subghz_sustained_carrier");
    c.add_reasonf("signal stayed %.1f dB above local floor for >= %u ms", static_cast<double>(delta),
                  static_cast<unsigned>(cfg_.max_burst_ms));
  } else if (repeated && ook_ask) {
    c.event_type.set("subghz_repeated_pattern");
    c.add_reasonf("%u identical %s bursts (timing fingerprint %08x) within %u ms",
                  static_cast<unsigned>(repeats), to_string(b.burst_mod),
                  static_cast<unsigned>(b.burst_fp), static_cast<unsigned>(cfg_.repeat_window_ms));
    c.add_reason("repeated pattern only; repetition alone does not establish an attack");
    ev.confidence = Confidence::Medium;
    if (!consumer_band && delta >= cfg_.strong_elevation_db) c.urgency = Urgency::Orange;
  } else if (repeated) {
    c.event_type.set("subghz_repeated_pattern");
    c.add_reasonf("%u bursts with matching timing fingerprint within %u ms",
                  static_cast<unsigned>(repeats), static_cast<unsigned>(cfg_.repeat_window_ms));
    ev.confidence = Confidence::Low;
  } else {
    c.event_type.set("subghz_burst");
    c.add_reasonf("single burst elevated %.1f dB above local noise floor", static_cast<double>(delta));
  }
  c.add_reasonf("noise floor %.1f dBm, peak %.1f dBm, delta %.1f dB, burst %u ms, repeats %u",
                static_cast<double>(b.floor_dbm), static_cast<double>(b.burst_peak_dbm),
                static_cast<double>(delta), static_cast<unsigned>(dur),
                static_cast<unsigned>(repeats));

  if (!consumer_band && b.dwell_bursts >= cfg_.persistent_emitter_bursts &&
      c.urgency == Urgency::Yellow) {
    c.urgency = Urgency::Orange;
    c.add_reasonf("%u bursts observed on this frequency within one dwell", 
                  static_cast<unsigned>(b.dwell_bursts));
  }
  if (consumer_band) {
    c.add_reason("433.92 MHz is a busy consumer band (weather stations, TPMS, doorbells, fobs); "
                 "urgency capped at yellow");
    if (static_cast<uint8_t>(c.urgency) > static_cast<uint8_t>(Urgency::Yellow)) {
      c.urgency = Urgency::Yellow;
    }
  }
  sink.emit(ev);
}

void SubGhzDetector::close_dwell(uint64_t now_ms, EventSink& sink) {
  BandState& b = bands_[current_band_];
  if (b.in_burst) end_burst(current_band_, now_ms, sink);

  const uint64_t observed = now_ms - dwell_start_ms_;
  SensorEvent ev;
  ev.init(kSensorCc1101, session_.c_str(), now_ms, wall_, EventKind::Coverage);
  fill_context(ev, current_band_);
  ev.radio.has_dwell = true;
  ev.radio.dwell_ms = cfg_.dwell_ms[current_band_];
  ev.classification.event_type.set("subghz_coverage");
  ev.classification.urgency = Urgency::Green;
  ev.classification.add_reason("sequential sweep: coverage applies to this frequency only");
  ev.set_uint("planned_dwell_ms", cfg_.dwell_ms[current_band_]);
  ev.set_uint("observed_ms", observed);
  ev.set_uint("samples", b.dwell_samples);
  const double occ = b.dwell_samples ? 100.0 * b.dwell_above / b.dwell_samples : 0.0;
  ev.set_float("occupancy_pct", occ, 1);
  ev.set_float("noise_floor_dbm", b.floor_dbm, 1);
  if (b.dwell_samples) {
    ev.set_float("rssi_peak_dbm", b.dwell_peak_dbm, 1);
  } else {
    ev.set_null("rssi_peak_dbm");
  }
  ev.set_uint("bursts", b.dwell_bursts);
  ev.set_bool("baseline_ready", baseline_ready(current_band_));
  ev.set_bool("sequential_sweep", true);
  ev.set_bool("simultaneous_reception", false);
  ev.set_uint("sweep_cycle", cycle_);
  if (observed > cfg_.dwell_ms[current_band_] + cfg_.retune_allowance_ms) {
    ev.set_uint("dwell_overrun_ms", observed - cfg_.dwell_ms[current_band_]);
  }
  ev.confidence = Confidence::High;
  sink.emit(ev);

  b.dwell_samples = 0;
  b.dwell_above = 0;
  b.dwell_bursts = 0;
  b.dwell_peak_dbm = -150.0f;
}

void SubGhzDetector::tick(uint64_t now_ms, EventSink& sink) {
  if (!started_ || retune_pending_) return;
  if (now_ms - dwell_start_ms_ < cfg_.dwell_ms[current_band_]) return;
  close_dwell(now_ms, sink);
  requested_band_ = static_cast<uint8_t>((current_band_ + 1) % kSubGhzBandCount);
  retune_pending_ = true;
  retune_request_ms_ = now_ms;
}

void SubGhzDetector::confirm_tuned(uint64_t now_ms, EventSink& sink) {
  if (!retune_pending_) return;
  const uint8_t from = current_band_;
  const uint8_t to = requested_band_;
  const uint64_t gap = now_ms >= retune_request_ms_ ? now_ms - retune_request_ms_ : 0;
  retune_pending_ = false;
  current_band_ = to;
  dwell_start_ms_ = now_ms;

  {
    SensorEvent ev;
    ev.init(kSensorCc1101, session_.c_str(), now_ms, wall_, EventKind::Gap);
    fill_context(ev, to);
    ev.classification.event_type.set("subghz_retune_gap");
    ev.classification.urgency = Urgency::Green;
    ev.classification.add_reasonf("receiver retuning %.2f -> %.2f MHz; nothing observed during gap",
                                  kSubGhzFreqMhz[from], kSubGhzFreqMhz[to]);
    ev.set_float("from_frequency_mhz", kSubGhzFreqMhz[from], 2);
    ev.set_float("to_frequency_mhz", kSubGhzFreqMhz[to], 2);
    ev.set_uint("gap_ms", gap);
    ev.set_str("gap_reason", "frequency_switch");
    ev.confidence = Confidence::High;
    sink.emit(ev);
  }

  if (to == 0) {
    // Completed a full cycle: account for time beyond the planned cycle length.
    ++cycle_;
    const uint64_t elapsed = now_ms - cycle_start_ms_;
    uint64_t planned = 0;
    for (size_t i = 0; i < kSubGhzBandCount; ++i) planned += cfg_.dwell_ms[i];
    planned += static_cast<uint64_t>(cfg_.retune_allowance_ms) * kSubGhzBandCount;
    if (elapsed > planned) {
      SensorEvent ev;
      ev.init(kSensorCc1101, session_.c_str(), now_ms, wall_, EventKind::Gap);
      ev.radio.radio.set("subghz");
      ev.classification.event_type.set("subghz_cycle_overrun_gap");
      ev.classification.urgency = Urgency::Green;
      ev.classification.add_reasonf("sweep cycle took %u ms vs planned %u ms; excess time was not "
                                    "spent observing scheduled dwells",
                                    static_cast<unsigned>(elapsed), static_cast<unsigned>(planned));
      ev.set_uint("cycle_elapsed_ms", elapsed);
      ev.set_uint("cycle_planned_ms", planned);
      ev.set_uint("gap_ms", elapsed - planned);
      ev.set_str("gap_reason", "cycle_overrun");
      ev.set_uint("sweep_cycle", cycle_ - 1);
      ev.confidence = Confidence::High;
      sink.emit(ev);
    }
    cycle_start_ms_ = now_ms;
  }
}

}  // namespace krestel
