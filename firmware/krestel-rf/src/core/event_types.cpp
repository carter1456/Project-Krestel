#include "krestel/event_types.h"

#include <cstdarg>
#include <cstdio>
#include <cstring>

namespace krestel {

const char* to_string(Urgency u) {
  switch (u) {
    case Urgency::Green: return "green";
    case Urgency::Yellow: return "yellow";
    case Urgency::Orange: return "orange";
    case Urgency::Red: return "red";
  }
  return "green";
}

const char* to_string(Confidence c) {
  switch (c) {
    case Confidence::Low: return "low";
    case Confidence::Medium: return "medium";
    case Confidence::High: return "high";
    case Confidence::Confirmed: return "confirmed";
  }
  return "low";
}

const char* to_string(EventKind k) {
  switch (k) {
    case EventKind::Observation: return "observation";
    case EventKind::Heartbeat: return "heartbeat";
    case EventKind::Coverage: return "coverage";
    case EventKind::Gap: return "gap";
    case EventKind::Status: return "status";
  }
  return "status";
}

const char* to_string(EvidenceBasis b) {
  return b == EvidenceBasis::Inferred ? "inferred" : "observed";
}

void RadioContext::clear() {
  radio.clear();
  has_frequency = false;
  frequency_mhz = 0.0;
  has_channel = false;
  channel = 0;
  has_dwell = false;
  dwell_ms = 0;
  has_band = false;
  band.clear();
  has_rat = false;
  rat.clear();
}

void Classification::clear() {
  event_type.clear();
  urgency = Urgency::Green;
  basis = EvidenceBasis::Observed;
  reason_count = 0;
  for (auto& r : reasons) r.clear();
}

void Classification::add_reason(const char* text) {
  if (reason_count >= kMaxReasons) return;
  reasons[reason_count].set(text);
  ++reason_count;
}

void Classification::add_reasonf(const char* fmt, ...) {
  if (reason_count >= kMaxReasons) return;
  char tmp[kReasonLen * 2];
  va_list ap;
  va_start(ap, fmt);
  std::vsnprintf(tmp, sizeof(tmp), fmt, ap);
  va_end(ap);
  reasons[reason_count].set(tmp);
  ++reason_count;
}

void SensorEvent::init(const char* sensor, const char* session, uint64_t mono_ms,
                       const char* wall, EventKind k) {
  sensor_id.set(sensor);
  session_id.set(session);
  monotonic_ms = mono_ms;
  has_wall_time = wall != nullptr;
  wall_time.set(wall);
  kind = k;
  radio.clear();
  measure_count = 0;
  measures_overflow = false;
  classification.clear();
  confidence = Confidence::Low;
}

MeasureValue* SensorEvent::slot(const char* key) {
  for (uint8_t i = 0; i < measure_count; ++i) {
    if (std::strncmp(measures[i].key, key, kMeasureKeyLen) == 0) return &measures[i].value;
  }
  if (measure_count >= kMaxMeasures) {
    measures_overflow = true;
    return nullptr;
  }
  Measurement& m = measures[measure_count++];
  std::strncpy(m.key, key, kMeasureKeyLen - 1);
  m.key[kMeasureKeyLen - 1] = '\0';
  m.value.s.clear();
  return &m.value;
}

void SensorEvent::set_int(const char* key, int64_t v) {
  if (auto* s = slot(key)) {
    s->type = ValueType::Int;
    s->i = v;
  }
}
void SensorEvent::set_uint(const char* key, uint64_t v) {
  if (auto* s = slot(key)) {
    s->type = ValueType::UInt;
    s->u = v;
  }
}
void SensorEvent::set_float(const char* key, double v, uint8_t decimals) {
  if (auto* s = slot(key)) {
    s->type = ValueType::Float;
    s->f = v;
    s->i = decimals;  // stored precision
  }
}
void SensorEvent::set_bool(const char* key, bool v) {
  if (auto* s = slot(key)) {
    s->type = ValueType::Bool;
    s->b = v;
  }
}
void SensorEvent::set_str(const char* key, const char* v) {
  if (auto* s = slot(key)) {
    s->type = ValueType::Str;
    s->s.set(v);
  }
}
void SensorEvent::set_null(const char* key) {
  if (auto* s = slot(key)) s->type = ValueType::Null;
}

}  // namespace krestel
