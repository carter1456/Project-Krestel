#include "krestel/ndjson_encoder.h"

#include <cmath>
#include <cstdio>
#include <cstring>

namespace krestel {

bool JsonWriter::put(char c) {
  if (!ok_) return false;
  if (len_ + 1 >= cap_) {
    ok_ = false;
    return false;
  }
  out_[len_++] = c;
  out_[len_] = '\0';
  return true;
}

bool JsonWriter::put(const char* s) {
  if (s == nullptr) return ok_;
  while (*s) {
    if (!put(*s++)) return false;
  }
  return ok_;
}

static bool utf8_seq_len(const unsigned char* p, size_t avail, size_t* n) {
  const unsigned char c = p[0];
  if (c < 0x80) {
    *n = 1;
    return true;
  }
  size_t need = 0;
  unsigned char min2 = 0x80, max2 = 0xBF;
  if (c >= 0xC2 && c <= 0xDF) {
    need = 2;
  } else if (c >= 0xE0 && c <= 0xEF) {
    need = 3;
    if (c == 0xE0) min2 = 0xA0;
    if (c == 0xED) max2 = 0x9F;  // reject surrogates
  } else if (c >= 0xF0 && c <= 0xF4) {
    need = 4;
    if (c == 0xF0) min2 = 0x90;
    if (c == 0xF4) max2 = 0x8F;
  } else {
    return false;
  }
  if (avail < need) return false;
  if (p[1] < min2 || p[1] > max2) return false;
  for (size_t i = 2; i < need; ++i) {
    if ((p[i] & 0xC0) != 0x80) return false;
  }
  *n = need;
  return true;
}

bool JsonWriter::put_escaped_string(const char* s, size_t n) {
  if (!put('"')) return false;
  const unsigned char* p = reinterpret_cast<const unsigned char*>(s);
  size_t i = 0;
  while (i < n) {
    const unsigned char c = p[i];
    if (c == '"') {
      if (!put("\\\"")) return false;
      ++i;
    } else if (c == '\\') {
      if (!put("\\\\")) return false;
      ++i;
    } else if (c == '\n') {
      if (!put("\\n")) return false;
      ++i;
    } else if (c == '\r') {
      if (!put("\\r")) return false;
      ++i;
    } else if (c == '\t') {
      if (!put("\\t")) return false;
      ++i;
    } else if (c == '\b') {
      if (!put("\\b")) return false;
      ++i;
    } else if (c == '\f') {
      if (!put("\\f")) return false;
      ++i;
    } else if (c < 0x20 || c == 0x7F) {
      char tmp[8];
      std::snprintf(tmp, sizeof(tmp), "\\u%04x", c);
      if (!put(tmp)) return false;
      ++i;
    } else if (c < 0x80) {
      if (!put(static_cast<char>(c))) return false;
      ++i;
    } else {
      size_t seq = 0;
      if (utf8_seq_len(p + i, n - i, &seq)) {
        for (size_t k = 0; k < seq; ++k) {
          if (!put(static_cast<char>(p[i + k]))) return false;
        }
        i += seq;
      } else {
        // Invalid byte from untrusted RF metadata: substitute U+FFFD.
        if (!put("\xEF\xBF\xBD")) return false;
        ++i;
      }
    }
  }
  return put('"');
}

bool JsonWriter::put_int(int64_t v) {
  char tmp[24];
  std::snprintf(tmp, sizeof(tmp), "%lld", static_cast<long long>(v));
  return put(tmp);
}

bool JsonWriter::put_uint(uint64_t v) {
  char tmp[24];
  std::snprintf(tmp, sizeof(tmp), "%llu", static_cast<unsigned long long>(v));
  return put(tmp);
}

bool JsonWriter::put_double(double v, int decimals) {
  if (!std::isfinite(v)) return put("null");
  if (decimals < 0) decimals = 0;
  if (decimals > 6) decimals = 6;
  char tmp[48];
  std::snprintf(tmp, sizeof(tmp), "%.*f", decimals, v);
  return put(tmp);
}

static bool put_fixed(JsonWriter& w, const char* s, size_t n, bool truncated) {
  if (truncated) w.mark_truncated();
  return w.put_escaped_string(s, n);
}

EncodeResult encode_ndjson(const SensorEvent& ev, char* out, size_t cap) {
  JsonWriter w(out, cap);
  w.put("{\"schema_version\":");
  w.put_escaped_string(kSchemaVersion, std::strlen(kSchemaVersion));
  w.put(",\"sensor_id\":");
  put_fixed(w, ev.sensor_id.buf, ev.sensor_id.len, ev.sensor_id.truncated);
  w.put(",\"session_id\":");
  put_fixed(w, ev.session_id.buf, ev.session_id.len, ev.session_id.truncated);
  w.put(",\"monotonic_ms\":");
  w.put_uint(ev.monotonic_ms);
  w.put(",\"wall_time\":");
  if (ev.has_wall_time) {
    put_fixed(w, ev.wall_time.buf, ev.wall_time.len, ev.wall_time.truncated);
  } else {
    w.put("null");
  }
  w.put(",\"event_kind\":\"");
  w.put(to_string(ev.kind));
  w.put("\"");

  // radio_context
  w.put(",\"radio_context\":{\"radio\":");
  put_fixed(w, ev.radio.radio.buf, ev.radio.radio.len, ev.radio.radio.truncated);
  if (ev.radio.has_frequency) {
    w.put(",\"frequency_mhz\":");
    w.put_double(ev.radio.frequency_mhz, 2);
  }
  if (ev.radio.has_channel) {
    w.put(",\"channel\":");
    w.put_int(ev.radio.channel);
  }
  if (ev.radio.has_band) {
    w.put(",\"band\":");
    put_fixed(w, ev.radio.band.buf, ev.radio.band.len, ev.radio.band.truncated);
  }
  if (ev.radio.has_rat) {
    w.put(",\"rat\":");
    put_fixed(w, ev.radio.rat.buf, ev.radio.rat.len, ev.radio.rat.truncated);
  }
  if (ev.radio.has_dwell) {
    w.put(",\"dwell_ms\":");
    w.put_uint(ev.radio.dwell_ms);
  }
  w.put("}");

  // measurements
  w.put(",\"measurements\":{");
  for (uint8_t i = 0; i < ev.measure_count; ++i) {
    const Measurement& m = ev.measures[i];
    if (i > 0) w.put(",");
    w.put_escaped_string(m.key, std::strlen(m.key));
    w.put(":");
    switch (m.value.type) {
      case ValueType::Null: w.put("null"); break;
      case ValueType::Int: w.put_int(m.value.i); break;
      case ValueType::UInt: w.put_uint(m.value.u); break;
      case ValueType::Float:
        w.put_double(m.value.f, static_cast<int>(m.value.i));
        break;
      case ValueType::Bool: w.put(m.value.b ? "true" : "false"); break;
      case ValueType::Str:
        put_fixed(w, m.value.s.buf, m.value.s.len, m.value.s.truncated);
        break;
    }
  }
  w.put("}");

  // classification
  const Classification& c = ev.classification;
  w.put(",\"classification\":{\"event_type\":");
  put_fixed(w, c.event_type.buf, c.event_type.len, c.event_type.truncated);
  w.put(",\"urgency\":\"");
  w.put(to_string(c.urgency));
  w.put("\",\"observed_vs_inferred\":\"");
  w.put(to_string(c.basis));
  w.put("\",\"reasons\":[");
  for (uint8_t i = 0; i < c.reason_count; ++i) {
    if (i > 0) w.put(",");
    put_fixed(w, c.reasons[i].buf, c.reasons[i].len, c.reasons[i].truncated);
  }
  w.put("]}");

  w.put(",\"confidence\":\"");
  w.put(to_string(ev.confidence));
  w.put("\"}\n");

  if (!w.ok()) {
    if (cap > 0) out[0] = '\0';
    return EncodeResult{false, 0, w.truncated() || ev.measures_overflow};
  }
  return EncodeResult{true, w.length(), w.truncated() || ev.measures_overflow};
}

}  // namespace krestel
