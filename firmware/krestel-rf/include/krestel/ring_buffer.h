#pragma once
// Fixed-size NDJSON line ring buffer for krestel-rf serial output.
//
// Concurrency: safe for single-producer / single-consumer use when Index is an
// atomic type (std::atomic<uint32_t>) and producer/consumer run on different
// cores. With the default uint32_t Index it is intended for single-context use,
// or for use inside a caller-provided critical section. Storage is fully static.
//
// Overflow policy: drop-newest. When full, push() rejects the new line and
// increments dropped_count (and dropped_bytes), so USB-CDC stalls never lose
// drop accounting silently. Lines longer than LineCap-1 are rejected and
// counted as dropped_oversize. Every stored line ends with '\n'.

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <atomic>
#include <type_traits>

namespace krestel {

template <size_t Slots, size_t LineCap, typename Index = uint32_t>
class NdjsonRingBuffer {
  static_assert(Slots >= 2, "ring buffer needs at least 2 slots");
  static_assert(LineCap >= 3, "line capacity too small");

 public:
  NdjsonRingBuffer() : head_(0), tail_(0) {}
  static uint32_t load(const Index& i) {
    if constexpr (std::is_class<Index>::value) {
      return i.load(std::memory_order_acquire);
    } else {
      return i;
    }
  }
  static void store(Index& i, uint32_t v) {
    if constexpr (std::is_class<Index>::value) {
      i.store(v, std::memory_order_release);
    } else {
      i = v;
    }
  }

  // Copies a complete line. A trailing '\n' is appended if missing.
  // Returns false if the line was dropped (full or oversize).
  bool push(const char* line, size_t len) {
    if (line == nullptr) return false;
    const bool has_nl = len > 0 && line[len - 1] == '\n';
    const size_t stored = has_nl ? len : len + 1;
    if (stored > LineCap - 1 || len == 0) {
      ++dropped_oversize_;
      ++dropped_count_;
      return false;
    }
    const uint32_t h = load(head_);
    const uint32_t t = load(tail_);
    if (h - t >= Slots) {
      ++dropped_count_;
      dropped_bytes_ += static_cast<uint32_t>(stored);
      return false;
    }
    Slot& s = slots_[h % Slots];
    std::memcpy(s.data, line, len);
    if (!has_nl) s.data[len] = '\n';
    s.data[stored] = '\0';
    s.len = static_cast<uint16_t>(stored);
    store(head_, h + 1);  // publish after data is written
    ++pushed_count_;
    return true;
  }

  bool push(const char* line) { return line ? push(line, std::strlen(line)) : false; }

  // Pops the oldest line into out (NUL-terminated). Returns false if empty or
  // if out is too small (line stays queued).
  bool pop(char* out, size_t cap, size_t* out_len = nullptr) {
    const uint32_t t = load(tail_);
    if (load(head_) == t) return false;
    const Slot& s = slots_[t % Slots];
    if (cap < static_cast<size_t>(s.len) + 1) return false;
    std::memcpy(out, s.data, s.len);
    out[s.len] = '\0';
    if (out_len) *out_len = s.len;
    store(tail_, t + 1);
    return true;
  }

  // Oldest queued line without removing it. nullptr if empty.
  const char* peek(size_t* len = nullptr) const {
    const uint32_t t = load(tail_);
    if (load(head_) == t) return nullptr;
    const Slot& s = slots_[t % Slots];
    if (len) *len = s.len;
    return s.data;
  }

  // Removes the oldest line (after it was fully transmitted).
  bool discard_front() {
    const uint32_t t = load(tail_);
    if (load(head_) == t) return false;
    store(tail_, t + 1);
    return true;
  }

  size_t size() const { return static_cast<size_t>(load(head_) - load(tail_)); }
  bool empty() const { return load(head_) == load(tail_); }
  bool full() const { return static_cast<size_t>(load(head_) - load(tail_)) >= Slots; }
  static constexpr size_t capacity() { return Slots; }
  static constexpr size_t line_capacity() { return LineCap - 1; }

  uint32_t dropped_count() const { return dropped_count_; }
  uint32_t dropped_bytes() const { return dropped_bytes_; }
  uint32_t dropped_oversize() const { return dropped_oversize_; }
  uint32_t pushed_count() const { return pushed_count_; }

 private:
  struct Slot {
    char data[LineCap];
    uint16_t len;
  };
  Slot slots_[Slots];
  Index head_;
  Index tail_;
  uint32_t dropped_count_ = 0;
  uint32_t dropped_bytes_ = 0;
  uint32_t dropped_oversize_ = 0;
  uint32_t pushed_count_ = 0;
};

}  // namespace krestel
