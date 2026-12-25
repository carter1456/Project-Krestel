#include "krestel/ble_tracker.h"

#include <cstdio>
#include <cstring>

namespace krestel {

const char* to_string(BleAddrType t) {
  switch (t) {
    case BleAddrType::Public: return "public";
    case BleAddrType::RandomStatic: return "random_static";
    case BleAddrType::ResolvablePrivate: return "resolvable_private";
    case BleAddrType::NonResolvablePrivate: return "non_resolvable_private";
    case BleAddrType::Unknown: break;
  }
  return "unknown";
}

void bytes_to_hex(const uint8_t* data, size_t len, char* out, size_t cap) {
  if (cap == 0) return;
  size_t o = 0;
  for (size_t i = 0; i < len && o + 2 < cap; ++i) {
    std::snprintf(out + o, cap - o, "%02x", data[i]);
    o += 2;
  }
  out[o] = '\0';
}

void addr_to_str(const uint8_t addr[6], char* out, size_t cap) {
  std::snprintf(out, cap, "%02x:%02x:%02x:%02x:%02x:%02x", addr[0], addr[1], addr[2], addr[3],
                addr[4], addr[5]);
}

uint32_t BleTracker::payload_fingerprint(const BleAdvertisement& adv) {
  if (!adv.has_mfg) return 0;
  uint32_t h = 2166136261u;
  h ^= adv.company_id & 0xFF; h *= 16777619u;
  h ^= adv.company_id >> 8; h *= 16777619u;
  for (uint8_t i = 0; i < adv.mfg_len && i < kBleMaxMfgData; ++i) {
    h ^= adv.mfg_data[i];
    h *= 16777619u;
  }
  return h == 0 ? 1u : h;
}

BleTracker::BleTracker(const BleConfig& cfg, const char* session_id) : cfg_(cfg) {
  session_.set(session_id);
  std::memset(entries_, 0, sizeof(entries_));
}

void BleTracker::set_session(const char* s) { session_.set(s); }
void BleTracker::set_wall_time(const char* w) { wall_ = w; }

size_t BleTracker::tracked_count() const {
  size_t n = 0;
  for (const auto& e : entries_) n += e.used ? 1 : 0;
  return n;
}

BleTracker::Entry* BleTracker::find(const uint8_t addr[6]) {
  for (auto& e : entries_) {
    if (e.used && std::memcmp(e.addr, addr, 6) == 0) return &e;
  }
  return nullptr;
}

uint32_t BleTracker::sightings_for(const uint8_t addr[6]) const {
  for (const auto& e : entries_) {
    if (e.used && std::memcmp(e.addr, addr, 6) == 0) return e.sightings;
  }
  return 0;
}

BleTracker::Entry* BleTracker::allocate(uint64_t now_ms) {
  // Prefer a free slot, then an expired slot, then the least-recently-seen slot.
  Entry* best = nullptr;
  for (auto& e : entries_) {
    if (!e.used) return &e;
    if (now_ms >= e.last_seen_ms && now_ms - e.last_seen_ms > cfg_.entry_expiry_ms) {
      if (!best || e.last_seen_ms < best->last_seen_ms) best = &e;
    }
  }
  if (!best) {
    for (auto& e : entries_) {
      if (!best || e.last_seen_ms < best->last_seen_ms) best = &e;
    }
  }
  if (best && best->used) ++evictions_;
  return best;
}

void BleTracker::base_event(SensorEvent& ev, uint64_t now_ms, const BleAdvertisement& adv,
                            const Entry& e) const {
  ev.init(kSensorBle, session_.c_str(), now_ms, wall_, EventKind::Observation);
  ev.radio.radio.set("ble");
  ev.radio.has_band = true;
  ev.radio.band.set("2.4GHz");
  char addr[20];
  addr_to_str(adv.addr, addr, sizeof(addr));
  ev.set_str("address", addr);
  ev.set_str("address_type", to_string(adv.addr_type));
  ev.set_int("rssi_dbm", adv.rssi_dbm);
  ev.set_bool("connectable", adv.connectable);
  if (adv.has_mfg) {
    char hex[kBleMaxMfgData * 2 + 1];
    bytes_to_hex(adv.mfg_data, adv.mfg_len, hex, sizeof(hex));
    ev.set_uint("company_id", adv.company_id);
    ev.set_str("manufacturer_data_hex", hex);  // hex-sanitized
    ev.set_uint("payload_fingerprint", e.fingerprint);
  }
  if (adv.name[0] != '\0') ev.set_str("name", adv.name);  // escaped by encoder
  ev.set_uint("sightings", e.sightings);
  ev.set_uint("first_seen_monotonic_ms", e.first_seen_ms);
  ev.set_uint("seen_duration_ms", now_ms >= e.first_seen_ms ? now_ms - e.first_seen_ms : 0);
}

void BleTracker::on_advertisement(uint64_t now_ms, const BleAdvertisement& adv, EventSink& sink) {
  ++total_ads_;
  Entry* e = find(adv.addr);

  if (e == nullptr) {
    const uint32_t fp = payload_fingerprint(adv);
    // Look for a different, recently seen address with the same fingerprint.
    const Entry* match = nullptr;
    uint8_t matching_addrs = 0;
    if (fp != 0) {
      for (const auto& o : entries_) {
        if (o.used && o.fingerprint == fp && std::memcmp(o.addr, adv.addr, 6) != 0 &&
            now_ms >= o.last_seen_ms && now_ms - o.last_seen_ms <= cfg_.rotation_window_ms) {
          ++matching_addrs;
          if (!match || o.last_seen_ms > match->last_seen_ms) match = &o;
        }
      }
    }

    e = allocate(now_ms);
    if (e == nullptr) return;
    std::memset(e, 0, sizeof(*e));
    e->used = true;
    std::memcpy(e->addr, adv.addr, 6);
    e->addr_type = adv.addr_type;
    e->fingerprint = fp;
    e->company_id = adv.company_id;
    e->first_seen_ms = now_ms;
    e->last_seen_ms = now_ms;
    e->sightings = 1;
    e->window_start_ms = now_ms;
    e->window_count = 1;
    e->baseline_rate = 0.0f;
    e->last_rssi = adv.rssi_dbm;

    SensorEvent ev;
    base_event(ev, now_ms, adv, *e);
    Classification& c = ev.classification;
    c.basis = EvidenceBasis::Observed;
    ev.confidence = Confidence::Low;
    if (match != nullptr) {
      char prev[20];
      addr_to_str(match->addr, prev, sizeof(prev));
      c.event_type.set("ble_addr_rotation_pattern");
      c.urgency = Urgency::Yellow;
      c.add_reasonf("new address carries the same manufacturer/payload fingerprint %08x as %s",
                    static_cast<unsigned>(fp), prev);
      c.add_reasonf("%u other recent address(es) share this fingerprint",
                    static_cast<unsigned>(matching_addrs));
      c.add_reason("address rotation is normal for many BLE devices; pattern recorded for review, "
                   "not a tracking accusation");
      ev.set_str("previous_address", prev);
      ev.set_uint("shared_fp_addresses", matching_addrs + 1u);
    } else {
      c.event_type.set("ble_unknown_device");
      c.urgency = Urgency::Yellow;
      c.add_reason("first sighting of this advertiser in the current tracking table");
      c.add_reason("unknown device recorded as an observation only; not classified as suspicious");
    }
    sink.emit(ev);
    return;
  }

  // Known address
  e->last_seen_ms = now_ms;
  e->last_rssi = adv.rssi_dbm;
  if (e->sightings < 0xFFFFFFFFu) ++e->sightings;
  if (e->window_count < 0xFFFF) ++e->window_count;

  const uint64_t win_elapsed = now_ms >= e->window_start_ms ? now_ms - e->window_start_ms : 0;
  if (win_elapsed >= cfg_.rate_window_ms) {
    const float rate = static_cast<float>(e->window_count) * 1000.0f / static_cast<float>(win_elapsed);
    if (e->baseline_rate > 0.0f && rate >= cfg_.rate_spike_min_per_s &&
        rate >= e->baseline_rate * cfg_.rate_spike_factor) {
      SensorEvent ev;
      base_event(ev, now_ms, adv, *e);
      ev.classification.event_type.set("ble_ad_rate_spike");
      ev.classification.urgency = Urgency::Yellow;
      ev.classification.basis = EvidenceBasis::Observed;
      ev.classification.add_reasonf("advertisement rate %.1f/s vs baseline %.1f/s over %u ms window",
                                    static_cast<double>(rate), static_cast<double>(e->baseline_rate),
                                    static_cast<unsigned>(win_elapsed));
      ev.set_float("ad_rate_per_s", rate, 2);
      ev.set_float("baseline_ad_rate_per_s", e->baseline_rate, 2);
      ev.confidence = Confidence::Medium;
      sink.emit(ev);
    } else {
      e->baseline_rate = e->baseline_rate > 0.0f ? 0.7f * e->baseline_rate + 0.3f * rate : rate;
    }
    e->window_start_ms = now_ms;
    e->window_count = 0;
  }

  if (!e->persistent_reported &&
      (e->sightings >= cfg_.persistent_min_sightings ||
       now_ms - e->first_seen_ms >= cfg_.persistent_min_duration_ms)) {
    e->persistent_reported = true;
    SensorEvent ev;
    base_event(ev, now_ms, adv, *e);
    ev.classification.event_type.set("ble_persistent_sighting");
    ev.classification.urgency = Urgency::Yellow;
    ev.classification.basis = EvidenceBasis::Observed;
    ev.classification.add_reasonf("advertiser seen %u times over %u ms in this session",
                                  static_cast<unsigned>(e->sightings),
                                  static_cast<unsigned>(now_ms - e->first_seen_ms));
    ev.classification.add_reason(
        "persistence is recorded for later review; it does not by itself indicate tracking");
    if (adv.addr_type == BleAddrType::ResolvablePrivate ||
        adv.addr_type == BleAddrType::NonResolvablePrivate) {
      ev.classification.add_reason(
          "advertiser uses a private random address, which may rotate; sighting history is kept "
          "per observed address");
    }
    ev.confidence = Confidence::Low;
    sink.emit(ev);
  }
}

}  // namespace krestel
