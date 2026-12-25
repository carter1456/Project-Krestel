#pragma once
// NDJSON v1.0 encoder for SensorEvent. Fixed buffers only, no heap.

#include <cstddef>

#include "krestel/event_types.h"

namespace krestel {

// Longest line the encoder will produce (including trailing '\n' and NUL).
constexpr size_t kMaxLineLen = 2048;

struct EncodeResult {
  bool ok;         // false if output buffer too small (nothing usable written)
  size_t length;   // bytes written, including trailing '\n', excluding NUL
  bool truncated;  // some field was truncated to fit its fixed storage
};

// Serializes one event as a single NDJSON line terminated by '\n' and NUL.
// cap must be > 0 for NUL termination; on failure out[0] = '\0'.
EncodeResult encode_ndjson(const SensorEvent& ev, char* out, size_t cap);

// Appends a JSON string literal (including surrounding quotes) for arbitrary
// untrusted bytes. Escapes '"', '\\', and all control bytes < 0x20 / 0x7F;
// passes valid UTF-8 through; replaces invalid UTF-8 bytes with U+FFFD.
// Returns false if it does not fit (writer is left in a failed state).
class JsonWriter {
 public:
  JsonWriter(char* out, size_t cap) : out_(out), cap_(cap), len_(0), ok_(cap > 0) {
    if (cap > 0) out_[0] = '\0';
  }
  bool ok() const { return ok_; }
  size_t length() const { return len_; }
  bool put(char c);
  bool put(const char* s);
  bool put_escaped_string(const char* s, size_t n);
  bool put_int(int64_t v);
  bool put_uint(uint64_t v);
  bool put_double(double v, int decimals);
  bool truncated() const { return truncated_; }
  void mark_truncated() { truncated_ = true; }

 private:
  char* out_;
  size_t cap_;
  size_t len_;
  bool ok_;
  bool truncated_ = false;
};

}  // namespace krestel
