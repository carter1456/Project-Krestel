// Project Krestel — krestel-rf portable core
// Event model matching docs/event-schema.md, NDJSON schema "1.0".
// No Arduino / ESP-IDF dependencies; no heap allocation.
#pragma once

#include <cstddef>
#include <cstdint>

namespace krestel {

constexpr const char* kSchemaVersion = "1.0";

// Sensor identifiers (PROJECT_KRESTEL.md §3).
constexpr const char* kSensorCellDiag = "cell-diag0";
constexpr const char* kSensorWifiMon = "wifi-mon0";
constexpr const char* kSensorBle = "esp32-ble0";
constexpr const char* kSensorCc1101 = "esp32-cc1101";
constexpr const char* kSensorKrestelRf = "krestel-rf";

enum class Urgency : uint8_t { Green = 0, Yellow, Orange, Red };
enum class Confidence : uint8_t { Low = 0, Medium, High, Confirmed };
enum class EventKind : uint8_t { Observation = 0, Heartbeat, Coverage, Gap, Status };

// Distinguishes measured/observed protocol or signal behavior from inferred intent.
enum class EvidenceBasis : uint8_t { Observed = 0, Inferred };

const char* to_string(Urgency u);
const char* to_string(Confidence c);
const char* to_string(EventKind k);
const char* to_string(EvidenceBasis b);

// Fixed capacities. Anything longer is truncated and flagged ("…truncated").
constexpr size_t kSensorIdLen = 20;
constexpr size_t kSessionIdLen = 40;
constexpr size_t kWallTimeLen = 28;  // "2026-12-24T15:28:00.123Z" + NUL
constexpr size_t kEventTypeLen = 40;
constexpr size_t kReasonLen = 128;
constexpr size_t kMaxReasons = 6;
// Heartbeats carry health counters plus the lockdown manifest; 20 silently
// dropped trailing heartbeat fields, so the fixed capacity is 40.
constexpr size_t kMaxMeasures = 40;
constexpr size_t kMeasureKeyLen = 28;
constexpr size_t kMeasureStrLen = 72;
constexpr size_t kRadioNameLen = 12;

template <size_t N>
struct FixedStr {
  char buf[N];
  uint16_t len;
  bool truncated;

  void clear() {
    buf[0] = '\0';
    len = 0;
    truncated = false;
  }
  // Copies up to N-1 bytes; marks truncated if input did not fit.
  void set(const char* s) {
    clear();
    if (s == nullptr) return;
    size_t n = 0;
    while (s[n] != '\0') ++n;
    const size_t copy = n < N - 1 ? n : N - 1;
    for (size_t i = 0; i < copy; ++i) buf[i] = s[i];
    buf[copy] = '\0';
    len = static_cast<uint16_t>(copy);
    truncated = n > copy;
  }
  const char* c_str() const { return buf; }
};

enum class ValueType : uint8_t { Null = 0, Int, UInt, Float, Bool, Str };

struct MeasureValue {
  ValueType type;
  int64_t i;
  uint64_t u;
  double f;
  bool b;
  FixedStr<kMeasureStrLen> s;
};

struct Measurement {
  char key[kMeasureKeyLen];
  MeasureValue value;
};

struct RadioContext {
  FixedStr<kRadioNameLen> radio;  // "cellular" | "wifi" | "subghz" | "ble" | "system"
  bool has_frequency;
  double frequency_mhz;
  bool has_channel;
  int32_t channel;
  bool has_dwell;
  uint32_t dwell_ms;
  bool has_band;
  FixedStr<kRadioNameLen> band;  // e.g. "2.4GHz", "LTE", "ISM433"
  bool has_rat;
  FixedStr<kRadioNameLen> rat;  // cellular RAT, e.g. "LTE"

  void clear();
};

struct Classification {
  FixedStr<kEventTypeLen> event_type;
  Urgency urgency;
  EvidenceBasis basis;
  FixedStr<kReasonLen> reasons[kMaxReasons];
  uint8_t reason_count;

  void clear();
  void add_reason(const char* text);
  // Formatted reason, printf-style. Truncated safely.
  void add_reasonf(const char* fmt, ...) __attribute__((format(printf, 2, 3)));
};

struct SensorEvent {
  FixedStr<kSensorIdLen> sensor_id;
  FixedStr<kSessionIdLen> session_id;
  uint64_t monotonic_ms;
  bool has_wall_time;  // false => serialized as null
  FixedStr<kWallTimeLen> wall_time;
  EventKind kind;
  RadioContext radio;
  Measurement measures[kMaxMeasures];
  uint8_t measure_count;
  Classification classification;
  Confidence confidence;
  bool measures_overflow;  // set if more measures were added than fit

  // Resets and fills the envelope. wall_time == nullptr => null.
  void init(const char* sensor, const char* session, uint64_t mono_ms, const char* wall,
            EventKind k);

  void set_int(const char* key, int64_t v);
  void set_uint(const char* key, uint64_t v);
  void set_float(const char* key, double v, uint8_t decimals = 1);
  void set_bool(const char* key, bool v);
  void set_str(const char* key, const char* v);
  void set_null(const char* key);

 private:
  MeasureValue* slot(const char* key);
};

}  // namespace krestel
