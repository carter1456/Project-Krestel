#pragma once
// Passive BLE GAP advertisement observation tracker (fixed memory, no heap).
//
// Distinguishes unknown devices (observations) from suspicious patterns:
//   ble_unknown_device        - first sighting of an advertiser (observation only)
//   ble_persistent_sighting   - same advertiser seen repeatedly / for a long time
//   ble_addr_rotation_pattern - new address carrying the same manufacturer/payload
//                               fingerprint as a recently seen different address
//   ble_ad_rate_spike         - advertisement rate well above the advertiser's baseline
// None of these classifications asserts malicious tracking.

#include <cstddef>
#include <cstdint>

#include "krestel/event_types.h"
#include "krestel/subghz_detector.h"  // EventSink

namespace krestel {

constexpr size_t kBleMaxMfgData = 31;
constexpr size_t kBleMaxName = 29;

enum class BleAddrType : uint8_t { Public = 0, RandomStatic, ResolvablePrivate, NonResolvablePrivate, Unknown };

const char* to_string(BleAddrType t);

struct BleAdvertisement {
  uint8_t addr[6];
  BleAddrType addr_type;
  int8_t rssi_dbm;
  bool has_mfg;
  uint16_t company_id;
  uint8_t mfg_data[kBleMaxMfgData];
  uint8_t mfg_len;
  char name[kBleMaxName + 1];  // raw, untrusted; may be empty
  bool connectable;
};

struct BleConfig {
  uint32_t persistent_min_sightings = 10;
  uint32_t persistent_min_duration_ms = 60000;
  uint32_t rate_window_ms = 5000;
  float rate_spike_factor = 4.0f;
  float rate_spike_min_per_s = 5.0f;
  uint32_t rotation_window_ms = 900000;  // 15 min
  uint32_t entry_expiry_ms = 1800000;    // 30 min unseen => slot reusable
};

class BleTracker {
 public:
  static constexpr size_t kCapacity = 48;

  BleTracker(const BleConfig& cfg, const char* session_id);
  void set_session(const char* s);
  void set_wall_time(const char* iso8601_utc);

  void on_advertisement(uint64_t now_ms, const BleAdvertisement& adv, EventSink& sink);

  size_t tracked_count() const;
  uint32_t evictions() const { return evictions_; }
  uint32_t total_advertisements() const { return total_ads_; }
  // Sightings recorded for an address, 0 if not tracked.
  uint32_t sightings_for(const uint8_t addr[6]) const;

  // Stable fingerprint of company id + manufacturer payload (0 if no mfg data).
  static uint32_t payload_fingerprint(const BleAdvertisement& adv);

 private:
  struct Entry {
    bool used;
    uint8_t addr[6];
    BleAddrType addr_type;
    uint32_t fingerprint;
    uint16_t company_id;
    uint64_t first_seen_ms;
    uint64_t last_seen_ms;
    uint32_t sightings;  // advertisements counted
    // rate window
    uint64_t window_start_ms;
    uint16_t window_count;
    float baseline_rate;
    bool persistent_reported;
    bool rate_spike_reported_window;
    int8_t last_rssi;
  };

  Entry* find(const uint8_t addr[6]);
  Entry* allocate(uint64_t now_ms);
  void base_event(SensorEvent& ev, uint64_t now_ms, const BleAdvertisement& adv,
                  const Entry& e) const;

  BleConfig cfg_;
  FixedStr<kSessionIdLen> session_;
  const char* wall_ = nullptr;
  Entry entries_[kCapacity];
  uint32_t evictions_ = 0;
  uint32_t total_ads_ = 0;
};

// Formats bytes as lowercase hex into out (NUL-terminated, truncated safely).
void bytes_to_hex(const uint8_t* data, size_t len, char* out, size_t cap);
void addr_to_str(const uint8_t addr[6], char* out, size_t cap);

}  // namespace krestel
