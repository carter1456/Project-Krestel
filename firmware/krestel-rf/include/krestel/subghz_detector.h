#pragma once
// Adaptive receive-only Sub-GHz detection engine (CC1101 front end).
//
// Observes RSSI on 315.0 / 433.92 / 868.0 / 915.0 MHz one frequency at a time.
// The four-frequency sweep is SEQUENTIAL observation, not simultaneous reception.
//
// Detection is relative to a per-frequency rolling local noise floor (lower-half
// median, resistant to short bursts), using relative RSSI elevation, burst
// duration, repetition rate, occupancy, modulation tag and a timing fingerprint.
// Repeated identical OOK/ASK bursts are reported as "subghz_repeated_pattern",
// never as a replay attack. 433.92 MHz consumer traffic stays visible but is
// capped at yellow urgency.

#include <cstddef>
#include <cstdint>

#include "krestel/event_types.h"

namespace krestel {

constexpr size_t kSubGhzBandCount = 4;
constexpr double kSubGhzFreqMhz[kSubGhzBandCount] = {315.00, 433.92, 868.00, 915.00};
constexpr const char* kSubGhzBandName[kSubGhzBandCount] = {"ISM315", "ISM433", "ISM868", "ISM915"};

enum SubGhzBand : uint8_t { Band315 = 0, Band433 = 1, Band868 = 2, Band915 = 3 };

enum class Modulation : uint8_t { Unknown = 0, Ook, Ask, Fsk };

const char* to_string(Modulation m);

// Output sink implemented by the owner (ring buffer on device, vector in tests).
class EventSink {
 public:
  virtual ~EventSink() = default;
  virtual void emit(const SensorEvent& ev) = 0;
};

struct SubGhzConfig {
  float elevation_on_db = 10.0f;     // burst starts at floor + this
  float elevation_off_db = 6.0f;     // burst ends below floor + this (hysteresis)
  float strong_elevation_db = 25.0f; // "strong" burst
  uint32_t min_burst_ms = 1;
  uint32_t max_burst_ms = 5000;      // longer => treated as carrier/occupancy
  uint32_t baseline_min_samples = 16; // floor warm-up before burst detection
  uint8_t repeated_pattern_min = 3;   // identical fingerprints within window
  uint32_t repeat_window_ms = 10000;
  uint32_t dwell_ms[kSubGhzBandCount] = {250, 500, 250, 250};  // 433.92 prioritized
  uint32_t retune_allowance_ms = 20;  // expected switch overhead per hop
  uint32_t persistent_emitter_bursts = 20;  // bursts in one dwell on non-consumer band
};

// Timing fingerprint from GDO0 edge capture (pulse widths in microseconds).
// Returns 0 when no pulses were captured.
uint32_t subghz_timing_fingerprint(const uint16_t* pulse_us, size_t count);

class SubGhzDetector {
 public:
  static constexpr size_t kFloorWindow = 32;
  static constexpr size_t kRecentBursts = 8;

  SubGhzDetector(const SubGhzConfig& cfg, const char* session_id);

  void set_session(const char* session_id);
  // Optional wall clock for human-readable records; nullptr => wall_time null.
  void set_wall_time(const char* iso8601_utc);

  // Starts the sequential sweep on band 0 at now_ms.
  void start(uint64_t now_ms, EventSink& sink);

  // Feed one RSSI sample (dBm) for the band currently being observed.
  // pulse fingerprint may be 0 if unavailable.
  void on_rssi(uint64_t now_ms, float rssi_dbm, Modulation mod, uint32_t fingerprint,
               EventSink& sink);

  // Advances the sequential sweep scheduler. Call regularly.
  void tick(uint64_t now_ms, EventSink& sink);

  // Sweep tuning handshake with the driver: true when the scheduler wants the
  // radio moved to requested_band(). The driver retunes (RX only) and calls
  // confirm_tuned().
  bool retune_pending() const { return retune_pending_; }
  uint8_t requested_band() const { return requested_band_; }
  void confirm_tuned(uint64_t now_ms, EventSink& sink);

  uint8_t current_band() const { return current_band_; }
  float noise_floor_dbm(uint8_t band) const;
  bool baseline_ready(uint8_t band) const;
  uint32_t sweep_cycle() const { return cycle_; }
  uint32_t bursts_total() const { return bursts_total_; }

 private:
  struct RecentBurst {
    uint32_t fingerprint;
    uint64_t end_ms;
    bool used;
  };
  struct BandState {
    float window[kFloorWindow];
    uint8_t window_count;
    uint8_t window_pos;
    uint32_t samples_seen;
    float floor_dbm;
    bool in_burst;
    uint64_t burst_start_ms;
    float burst_peak_dbm;
    uint32_t burst_fp;
    Modulation burst_mod;
    RecentBurst recent[kRecentBursts];
    uint8_t recent_pos;
    // per-dwell stats
    uint32_t dwell_samples;
    uint32_t dwell_above;
    uint32_t dwell_bursts;
    float dwell_peak_dbm;
  };

  void update_floor(BandState& b, float rssi);
  void recompute_floor(BandState& b);
  void end_burst(uint8_t band, uint64_t now_ms, EventSink& sink);
  void close_dwell(uint64_t now_ms, EventSink& sink);
  uint8_t count_repeats(BandState& b, uint32_t fp, uint64_t now_ms);
  void remember(BandState& b, uint32_t fp, uint64_t now_ms);
  void fill_context(SensorEvent& ev, uint8_t band) const;
  void emit_status(uint64_t now_ms, uint8_t band, const char* type, const char* reason,
                   EventSink& sink);

  SubGhzConfig cfg_;
  FixedStr<kSessionIdLen> session_;
  const char* wall_ = nullptr;
  BandState bands_[kSubGhzBandCount];
  bool started_ = false;
  uint8_t current_band_ = 0;
  uint8_t requested_band_ = 0;
  bool retune_pending_ = false;
  uint64_t dwell_start_ms_ = 0;
  uint64_t retune_request_ms_ = 0;
  uint64_t cycle_start_ms_ = 0;
  uint32_t cycle_ = 0;
  uint32_t bursts_total_ = 0;
};

}  // namespace krestel
