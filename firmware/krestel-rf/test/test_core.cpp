// Host unit tests for the krestel-rf portable core.
// Build: g++ -std=c++17 -Wall -Wextra -Werror -O2 -Iinclude test/test_core.cpp src/core/*.cpp -o /tmp/test_core
// Emits sample NDJSON lines prefixed with "NDJSON " for external JSON validation.

#include <atomic>
#include <cstdlib>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

// The receive-only compile-fail tests invoke the compiler as a subprocess.
// Keep sensible defaults so the documented standalone host-test command works;
// CI or a cross-platform harness may override either macro at compile time.
#ifndef KRESTEL_TEST_CXX
#define KRESTEL_TEST_CXX "c++"
#endif
#ifndef KRESTEL_TEST_INCLUDE
#define KRESTEL_TEST_INCLUDE "include"
#endif

#include "krestel/ble_tracker.h"
#include "krestel/cc1101_rx_guard.h"
#include "krestel/event_types.h"
#include "krestel/ndjson_encoder.h"
#include "krestel/ring_buffer.h"
#include "krestel/rx_lock.h"
#include "krestel/subghz_detector.h"

using namespace krestel;

static int g_checks = 0;
static int g_fail = 0;

#define CHECK(cond)                                                                      \
  do {                                                                                   \
    ++g_checks;                                                                          \
    if (!(cond)) {                                                                       \
      ++g_fail;                                                                          \
      std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                         \
    }                                                                                    \
  } while (0)

struct CollectSink : EventSink {
  std::vector<SensorEvent> events;
  std::vector<std::string> lines;
  void emit(const SensorEvent& ev) override {
    events.push_back(ev);
    char buf[kMaxLineLen];
    EncodeResult r = encode_ndjson(ev, buf, sizeof(buf));
    if (r.ok) {
      lines.emplace_back(buf, r.length);
      std::printf("NDJSON %s", buf);
    } else {
      ++g_fail;
      std::printf("FAIL encode\n");
    }
  }
  size_t count_type(const char* t) const {
    size_t n = 0;
    for (const auto& e : events)
      if (std::strcmp(e.classification.event_type.c_str(), t) == 0) ++n;
    return n;
  }
};

static bool has_key(const std::string& line, const char* key) {
  return line.find(std::string("\"") + key + "\":") != std::string::npos;
}

static void check_envelope(const std::string& line) {
  for (const char* k : {"schema_version", "sensor_id", "session_id", "monotonic_ms", "wall_time",
                        "event_kind", "radio_context", "measurements", "classification",
                        "confidence"}) {
    if (!has_key(line, k)) std::printf("  missing %s in %s", k, line.c_str());
    CHECK(has_key(line, k));
  }
  CHECK(line.find("\"schema_version\":\"1.0\"") != std::string::npos);
  CHECK(!line.empty() && line.back() == '\n');
  CHECK(line.find('\n') == line.size() - 1);
}

// ---------------------------------------------------------------- guard
static void test_guard() {
  std::printf("[cc1101_rx_guard]\n");
  CHECK(cc1101_rx_allowed(CC1101_SRX));
  CHECK(cc1101_rx_allowed(CC1101_SIDLE));
  CHECK(cc1101_rx_allowed(CC1101_SFRX));
  CHECK(cc1101_rx_allowed(CC1101_SCAL));
  CHECK(cc1101_rx_allowed(CC1101_SRES));
  CHECK(cc1101_rx_allowed(CC1101_SNOP));
  CHECK(cc1101_rx_allowed(0x0D));  // FREQ2 write
  CHECK(!cc1101_rx_allowed(0x4D));  // burst config write: refused by lockdown (unused by driver)
  CHECK(cc1101_rx_allowed(CC1101_RXFIFO_SINGLE_READ));
  CHECK(cc1101_rx_allowed(CC1101_RXFIFO_BURST_READ));
  CHECK(cc1101_rx_allowed(0xF4));  // RSSI status read

  CHECK(!cc1101_rx_allowed(0x35));  // STX
  CHECK(!cc1101_rx_allowed(0x31));  // SFSTXON
  CHECK(!cc1101_rx_allowed(0x3F));  // TX FIFO single write
  CHECK(!cc1101_rx_allowed(0x7F));  // TX FIFO burst write
  CHECK(!cc1101_rx_allowed(0x3B));  // SFTX
  CHECK(!cc1101_rx_allowed(0x3E));  // PATABLE write
  CHECK(!cc1101_rx_allowed(0x7E));  // PATABLE burst write
  CHECK(cc1101_classify(0x35) == Cc1101Access::RejectedTxStrobe);
  CHECK(cc1101_classify(0x31) == Cc1101Access::RejectedTxStrobe);
  CHECK(cc1101_classify(0x3F) == Cc1101Access::RejectedTxFifo);
  CHECK(cc1101_classify(0x7F) == Cc1101Access::RejectedTxFifo);

  // Exhaustive: no header that can start a transmission is allowed.
  for (int h = 0; h < 256; ++h) {
    const uint8_t b = static_cast<uint8_t>(h);
    if (b == 0x35 || b == 0x31 || b == 0x3F || b == 0x7F || b == 0x75 || b == 0x71) {
      CHECK(!cc1101_rx_allowed(b));
    }
  }
}

// ---------------------------------------------------------------- encoder
static void test_encoder() {
  std::printf("[ndjson_encoder]\n");
  char out[kMaxLineLen];

  // Hostile / untrusted string: quote, backslash, newline, CR, tab, control bytes,
  // DEL, invalid UTF-8, valid UTF-8.
  const char hostile[] = "evil\"\\\n\r\t\x01\x1f\x7f\xff\xfe" "caf\xC3\xA9" "<script>";
  SensorEvent ev;
  ev.init(kSensorWifiMon, "walk-hostile", 1234, nullptr, EventKind::Observation);
  ev.radio.radio.set("wifi");
  ev.radio.has_channel = true;
  ev.radio.channel = 6;
  ev.set_str("ssid", hostile);
  ev.classification.event_type.set("wifi_duplicate_ssid");
  ev.classification.urgency = Urgency::Yellow;
  ev.classification.add_reason(hostile);
  ev.confidence = Confidence::Low;
  EncodeResult r = encode_ndjson(ev, out, sizeof(out));
  CHECK(r.ok);
  std::string line(out);
  std::printf("NDJSON %s", out);
  check_envelope(line);
  CHECK(line.find("\\\"") != std::string::npos);
  CHECK(line.find("\\\\") != std::string::npos);
  CHECK(line.find("\\n") != std::string::npos);
  CHECK(line.find("\\r") != std::string::npos);
  CHECK(line.find("\\t") != std::string::npos);
  CHECK(line.find("\\u0001") != std::string::npos);
  CHECK(line.find("\\u001f") != std::string::npos);
  CHECK(line.find("\\u007f") != std::string::npos);
  CHECK(line.find("\xEF\xBF\xBD") != std::string::npos);  // invalid bytes -> U+FFFD
  CHECK(line.find("caf\xC3\xA9") != std::string::npos);   // valid UTF-8 preserved
  // No raw control bytes remain.
  for (unsigned char ch : line.substr(0, line.size() - 1)) CHECK(ch >= 0x20);
  CHECK(line.find("\"wall_time\":null") != std::string::npos);

  // Every event kind encodes, with wall time present.
  for (EventKind k : {EventKind::Observation, EventKind::Heartbeat, EventKind::Coverage,
                      EventKind::Gap, EventKind::Status}) {
    SensorEvent e;
    e.init(kSensorKrestelRf, "walk-kinds", 99, "2026-12-24T15:28:00.000Z", k);
    e.radio.radio.set("system");
    e.set_int("neg", -42);
    e.set_uint("big", 18446744073709551615ULL);
    e.set_float("f", 433.92, 2);
    e.set_bool("b", true);
    e.set_null("n");
    e.classification.event_type.set(to_string(k));
    r = encode_ndjson(e, out, sizeof(out));
    CHECK(r.ok);
    std::string l(out);
    std::printf("NDJSON %s", out);
    check_envelope(l);
    CHECK(l.find(std::string("\"event_kind\":\"") + to_string(k) + "\"") != std::string::npos);
    CHECK(l.find("\"wall_time\":\"2026-12-24T15:28:00.000Z\"") != std::string::npos);
    CHECK(l.find("\"big\":18446744073709551615") != std::string::npos);
    CHECK(l.find("\"neg\":-42") != std::string::npos);
    CHECK(l.find("\"n\":null") != std::string::npos);
  }

  // Too-small output buffer fails cleanly.
  char small[16];
  r = encode_ndjson(ev, small, sizeof(small));
  CHECK(!r.ok);
  CHECK(small[0] == '\0');

  // Overlong untrusted string is truncated, never overflowed.
  std::string big(500, 'A');
  SensorEvent t;
  t.init(kSensorBle, "s", 1, nullptr, EventKind::Observation);
  t.set_str("name", big.c_str());
  r = encode_ndjson(t, out, sizeof(out));
  CHECK(r.ok);
  CHECK(r.truncated);
}

// ---------------------------------------------------------------- ring buffer
static void test_ring() {
  std::printf("[ring_buffer]\n");
  NdjsonRingBuffer<4, 32> rb;
  char out[64];
  CHECK(rb.empty());
  CHECK(rb.push("a"));
  CHECK(rb.push("b\n"));
  CHECK(rb.push("c"));
  CHECK(rb.push("d"));
  CHECK(rb.full());
  CHECK(rb.size() == 4);
  CHECK(!rb.push("e"));  // overflow
  CHECK(rb.dropped_count() == 1);
  CHECK(!rb.push("f"));
  CHECK(rb.dropped_count() == 2);

  const char* expect[] = {"a\n", "b\n", "c\n", "d\n"};
  for (int i = 0; i < 4; ++i) {
    size_t n = 0;
    CHECK(rb.pop(out, sizeof(out), &n));
    CHECK(std::strcmp(out, expect[i]) == 0);
    CHECK(n == 2);
  }
  CHECK(!rb.pop(out, sizeof(out)));
  CHECK(rb.dropped_count() == 2);

  // Wraparound with interleaved push/pop, verify FIFO order.
  NdjsonRingBuffer<3, 32> w;
  int next_push = 0, next_pop = 0;
  for (int step = 0; step < 200; ++step) {
    for (int k = 0; k < (step % 3) + 1; ++k) {
      char l[16];
      std::snprintf(l, sizeof(l), "%d", next_push);
      if (w.push(l)) ++next_push;
    }
    if (step % 2 == 0 && w.pop(out, sizeof(out))) {
      CHECK(std::atoi(out) == next_pop);
      ++next_pop;
    }
  }
  while (w.pop(out, sizeof(out))) {
    CHECK(std::atoi(out) == next_pop);
    ++next_pop;
  }
  CHECK(next_pop == next_push);

  // Sustained overflow: fill, then push many more; accounting exact, contents intact.
  NdjsonRingBuffer<5, 32> o;
  for (int i = 0; i < 5; ++i) {
    char l[16];
    std::snprintf(l, sizeof(l), "L%d", i);
    CHECK(o.push(l));
  }
  for (int i = 0; i < 1000; ++i) CHECK(!o.push("X"));
  CHECK(o.dropped_count() == 1000);
  for (int i = 0; i < 5; ++i) {
    char l[16];
    std::snprintf(l, sizeof(l), "L%d\n", i);
    CHECK(o.pop(out, sizeof(out)));
    CHECK(std::strcmp(out, l) == 0);
  }

  // Oversize line rejected and counted.
  NdjsonRingBuffer<2, 8> s;
  CHECK(!s.push("0123456789"));
  CHECK(s.dropped_oversize() == 1);
  CHECK(s.dropped_count() == 1);
  CHECK(s.push("abc"));

  // Atomic index variant (SPSC-friendly) behaves identically.
  NdjsonRingBuffer<2, 16, std::atomic<uint32_t>> at;
  CHECK(at.push("p"));
  CHECK(at.push("q"));
  CHECK(!at.push("r"));
  CHECK(at.dropped_count() == 1);
  CHECK(at.pop(out, sizeof(out)) && std::strcmp(out, "p\n") == 0);
}

// ---------------------------------------------------------------- sub-ghz
static void feed_quiet(SubGhzDetector& d, CollectSink& s, uint64_t& t, int n, float base) {
  for (int i = 0; i < n; ++i) {
    const float jitter = static_cast<float>((i * 7) % 5) - 2.0f;  // -2..+2 dB
    d.on_rssi(t, base + jitter, Modulation::Unknown, 0, s);
    t += 1;
  }
}

static void feed_burst(SubGhzDetector& d, CollectSink& s, uint64_t& t, int ms, float level,
                       Modulation m, uint32_t fp) {
  for (int i = 0; i < ms; ++i) {
    d.on_rssi(t, level, m, fp, s);
    t += 1;
  }
  d.on_rssi(t, -104.0f, Modulation::Unknown, 0, s);
  t += 1;
}

static void test_subghz() {
  std::printf("[subghz_detector]\n");
  SubGhzConfig cfg;
  SubGhzDetector d(cfg, "walk-subghz");
  CollectSink sink;
  uint64_t t = 0;
  d.start(t, sink);

  // Baseline convergence on 315 MHz around -104 dBm, with a few spikes during warm-up.
  for (int i = 0; i < 40; ++i) {
    float v = -104.0f + static_cast<float>((i * 7) % 5) - 2.0f;
    if (i == 5 || i == 10) v = -70.0f;  // spikes during warm-up only
    d.on_rssi(t++, v, Modulation::Unknown, 0, sink);
  }
  const float floor315 = d.noise_floor_dbm(Band315);
  CHECK(d.baseline_ready(Band315));
  CHECK(floor315 > -108.0f && floor315 < -100.0f);

  // Burst below adaptive threshold (floor + 10): fixed -95 dBm is only ~9 dB above => none? 
  // Use +6 dB: should not trigger.
  const size_t before = sink.events.size();
  feed_burst(d, sink, t, 5, floor315 + 6.0f, Modulation::Ook, 0x1111);
  CHECK(sink.count_type("subghz_burst") == 0);

  // Burst well above floor triggers single-indicator early warning.
  feed_burst(d, sink, t, 8, floor315 + 20.0f, Modulation::Ook, 0x2222);
  CHECK(sink.count_type("subghz_burst") == 1);
  bool found = false;
  for (const auto& e : sink.events) {
    if (std::strcmp(e.classification.event_type.c_str(), "subghz_burst") == 0) {
      found = true;
      CHECK(e.classification.urgency == Urgency::Yellow);
      CHECK(e.confidence == Confidence::Low);
      CHECK(e.classification.reason_count >= 2);
      CHECK(e.kind == EventKind::Observation);
      bool has_floor = false, has_delta = false, has_burst = false, has_rep = false;
      for (uint8_t i = 0; i < e.measure_count; ++i) {
        has_floor |= std::strcmp(e.measures[i].key, "noise_floor_dbm") == 0;
        has_delta |= std::strcmp(e.measures[i].key, "elevation_db") == 0;
        has_burst |= std::strcmp(e.measures[i].key, "burst_ms") == 0;
        has_rep |= std::strcmp(e.measures[i].key, "repeats_in_window") == 0;
      }
      CHECK(has_floor && has_delta && has_burst && has_rep);
    }
  }
  CHECK(found);
  (void)before;
  // Floor stays stable after bursts.
  feed_quiet(d, sink, t, 20, -104.0f);
  CHECK(d.noise_floor_dbm(Band315) > -108.0f && d.noise_floor_dbm(Band315) < -100.0f);

  // Sequential sweep: drive time forward and confirm retunes; record band order.
  std::vector<int> order;
  order.push_back(d.current_band());
  auto advance_to_next = [&](void) {
    // ensure dwell elapses
    t += cfg.dwell_ms[d.current_band()] + 1;
    d.tick(t, sink);
    CHECK(d.retune_pending());
    t += 3;  // retune time
    d.confirm_tuned(t, sink);
    order.push_back(d.current_band());
  };

  // Move 315 -> 433.92
  advance_to_next();
  CHECK(d.current_band() == Band433);

  // 433.92 MHz consumer traffic: strong, repeated identical OOK bursts.
  feed_quiet(d, sink, t, 40, -100.0f);
  const float floor433 = d.noise_floor_dbm(Band433);
  CHECK(floor433 > -104.0f && floor433 < -96.0f);
  for (int i = 0; i < 6; ++i) {
    feed_burst(d, sink, t, 6, floor433 + 40.0f, Modulation::Ook, 0xABCD1234);
    feed_quiet(d, sink, t, 10, -100.0f);
  }
  size_t rep433 = 0;
  for (const auto& e : sink.events) {
    const char* ty = e.classification.event_type.c_str();
    if (e.radio.has_frequency && e.radio.frequency_mhz > 433.0 && e.radio.frequency_mhz < 434.5 &&
        e.kind == EventKind::Observation) {
      CHECK(e.classification.urgency == Urgency::Yellow);  // never orange/red on 433.92
      if (std::strcmp(ty, "subghz_repeated_pattern") == 0) {
        ++rep433;
        CHECK(e.confidence == Confidence::Medium || e.confidence == Confidence::Low);
      }
    }
    CHECK(std::strstr(ty, "replay") == nullptr);
  }
  CHECK(rep433 >= 1);

  // 433.92 -> 868 -> 915 -> 315
  advance_to_next();
  CHECK(d.current_band() == Band868);
  feed_quiet(d, sink, t, 40, -106.0f);
  // Repeated identical pattern on 868 with strong elevation => orange allowed (not consumer cap).
  for (int i = 0; i < 4; ++i) {
    feed_burst(d, sink, t, 6, -70.0f, Modulation::Ask, 0x5555);
    feed_quiet(d, sink, t, 10, -106.0f);
  }
  bool orange868 = false;
  for (const auto& e : sink.events) {
    if (std::strcmp(e.classification.event_type.c_str(), "subghz_repeated_pattern") == 0 &&
        e.radio.frequency_mhz > 867.0 && e.radio.frequency_mhz < 869.0 &&
        e.classification.urgency == Urgency::Orange) {
      orange868 = true;
    }
  }
  CHECK(orange868);

  advance_to_next();
  CHECK(d.current_band() == Band915);
  advance_to_next();
  CHECK(d.current_band() == Band315);
  CHECK(order.size() == 5);
  CHECK(order[0] == 0 && order[1] == 1 && order[2] == 2 && order[3] == 3 && order[4] == 0);
  CHECK(d.sweep_cycle() == 1);

  CHECK(sink.count_type("subghz_coverage") == 4);
  CHECK(sink.count_type("subghz_retune_gap") == 4);

  // Coverage records name each of the 4 bands and state sequential observation.
  bool cov[4] = {false, false, false, false};
  for (size_t i = 0; i < sink.events.size(); ++i) {
    const SensorEvent& e = sink.events[i];
    if (e.kind == EventKind::Coverage) {
      for (int b = 0; b < 4; ++b)
        if (e.radio.frequency_mhz == kSubGhzFreqMhz[b]) cov[b] = true;
      CHECK(sink.lines[i].find("\"simultaneous_reception\":false") != std::string::npos);
      CHECK(sink.lines[i].find("\"sequential_sweep\":true") != std::string::npos);
    }
    if (e.kind == EventKind::Gap) {
      CHECK(sink.lines[i].find("\"gap_ms\":") != std::string::npos);
    }
  }
  CHECK(cov[0] && cov[1] && cov[2] && cov[3]);

  // Cycle overrun: delay retune confirmation so the cycle exceeds plan.
  uint64_t t2 = t;
  t2 += cfg.dwell_ms[d.current_band()] + 1;
  d.tick(t2, sink);
  t2 += 500;  // long stall during retune
  d.confirm_tuned(t2, sink);
  for (int hop = 0; hop < 3; ++hop) {
    t2 += cfg.dwell_ms[d.current_band()] + 1;
    d.tick(t2, sink);
    t2 += 3;
    d.confirm_tuned(t2, sink);
  }
  CHECK(d.current_band() == Band315);
  CHECK(sink.count_type("subghz_cycle_overrun_gap") >= 1);

  // Timing fingerprint: identical pulse trains match, jitter within bucket tolerated.
  const uint16_t p1[] = {350, 700, 350, 1050};
  const uint16_t p2[] = {360, 690, 355, 1040};
  const uint16_t p3[] = {700, 350, 700, 350};
  CHECK(subghz_timing_fingerprint(p1, 4) == subghz_timing_fingerprint(p2, 4));
  CHECK(subghz_timing_fingerprint(p1, 4) != subghz_timing_fingerprint(p3, 4));
  CHECK(subghz_timing_fingerprint(nullptr, 0) == 0);

  for (const auto& l : sink.lines) check_envelope(l);
  for (const auto& l : sink.lines) CHECK(l.find("replay") == std::string::npos);
}

// ---------------------------------------------------------------- BLE
static BleAdvertisement make_adv(const uint8_t addr[6], BleAddrType type, uint16_t company,
                                 const uint8_t* payload, uint8_t len) {
  BleAdvertisement a;
  std::memset(&a, 0, sizeof(a));
  std::memcpy(a.addr, addr, 6);
  a.addr_type = type;
  a.rssi_dbm = -70;
  if (payload) {
    a.has_mfg = true;
    a.company_id = company;
    std::memcpy(a.mfg_data, payload, len);
    a.mfg_len = len;
  }
  return a;
}

static void test_ble() {
  std::printf("[ble_tracker]\n");
  BleConfig cfg;
  BleTracker tr(cfg, "walk-ble");
  CollectSink sink;
  const uint8_t payload[] = {0x12, 0x19, 0x00, 0xDE, 0xAD, 0xBE, 0xEF};
  const uint8_t a1[6] = {0x4A, 0x11, 0x22, 0x33, 0x44, 0x55};

  uint64_t t = 1000;
  tr.on_advertisement(t, make_adv(a1, BleAddrType::ResolvablePrivate, 0x004C, payload, 7), sink);
  CHECK(sink.count_type("ble_unknown_device") == 1);
  {
    const SensorEvent& e = sink.events.back();
    CHECK(e.confidence == Confidence::Low);
    CHECK(e.classification.urgency == Urgency::Yellow);
    const std::string& l = sink.lines.back();
    CHECK(l.find("malicious") == std::string::npos);
    CHECK(l.find("\"manufacturer_data_hex\":\"121900deadbeef\"") != std::string::npos);
    CHECK(l.find("not classified as suspicious") != std::string::npos);
  }

  // Persistent sightings: same address at ~1/s.
  for (int i = 0; i < 12; ++i) {
    t += 1000;
    tr.on_advertisement(t, make_adv(a1, BleAddrType::ResolvablePrivate, 0x004C, payload, 7), sink);
  }
  CHECK(tr.sightings_for(a1) == 13);
  CHECK(sink.count_type("ble_persistent_sighting") == 1);

  // Address rotation: new random address, same manufacturer fingerprint.
  const uint8_t a2[6] = {0x62, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE};
  t += 1000;
  tr.on_advertisement(t, make_adv(a2, BleAddrType::ResolvablePrivate, 0x004C, payload, 7), sink);
  CHECK(sink.count_type("ble_addr_rotation_pattern") == 1);
  CHECK(sink.lines.back().find("\"previous_address\":\"4a:11:22:33:44:55\"") != std::string::npos);
  CHECK(sink.events.back().classification.urgency != Urgency::Red);

  // Different payload => plain unknown device.
  const uint8_t other[] = {0x02, 0x15, 0x01};
  const uint8_t a3[6] = {0x70, 0x01, 0x02, 0x03, 0x04, 0x05};
  t += 100;
  tr.on_advertisement(t, make_adv(a3, BleAddrType::RandomStatic, 0x0059, other, 3), sink);
  CHECK(sink.count_type("ble_unknown_device") == 2);

  // Ad-rate spike: baseline ~1/s, then ~20/s.
  BleTracker tr2(cfg, "walk-ble2");
  CollectSink s2;
  const uint8_t b1[6] = {0x11, 0x22, 0x33, 0x44, 0x55, 0x66};
  uint64_t u = 0;
  for (int i = 0; i < 30; ++i) {  // ~1 per second for 30 s
    tr2.on_advertisement(u, make_adv(b1, BleAddrType::Public, 0, nullptr, 0), s2);
    u += 1000;
  }
  CHECK(s2.count_type("ble_ad_rate_spike") == 0);
  for (int i = 0; i < 200; ++i) {  // 20 per second for 10 s
    tr2.on_advertisement(u, make_adv(b1, BleAddrType::Public, 0, nullptr, 0), s2);
    u += 50;
  }
  CHECK(s2.count_type("ble_ad_rate_spike") >= 1);
  for (const auto& e : s2.events) CHECK(e.classification.urgency != Urgency::Red);

  // Bounded table overflow: many distinct advertisers.
  BleTracker tr3(cfg, "walk-ble3");
  CollectSink s3;
  for (int i = 0; i < 500; ++i) {
    uint8_t addr[6] = {0x20, 0, 0, 0, static_cast<uint8_t>(i >> 8), static_cast<uint8_t>(i & 0xFF)};
    tr3.on_advertisement(static_cast<uint64_t>(i) * 10, make_adv(addr, BleAddrType::Public, 0, nullptr, 0),
                         s3);
    CHECK(tr3.tracked_count() <= BleTracker::kCapacity);
  }
  CHECK(tr3.tracked_count() == BleTracker::kCapacity);
  CHECK(tr3.evictions() == 500 - BleTracker::kCapacity);
  CHECK(s3.count_type("ble_unknown_device") == 500);

  // Hostile BLE name is escaped in output.
  BleAdvertisement h = make_adv(a3, BleAddrType::Public, 0, nullptr, 0);
  std::strcpy(h.name, "\"}</script>\n");
  CollectSink s4;
  BleTracker tr4(cfg, "walk-ble4");
  tr4.on_advertisement(0, h, s4);

  for (auto* s : {&sink, &s2, &s3, &s4})
    for (const auto& l : s->lines) check_envelope(l);
}

// ---------------------------------------------------------------- heartbeat sample
static void emit_heartbeat_sample() {
  SensorEvent ev;
  ev.init(kSensorKrestelRf, "rf-1a2b3c4d", 600000, nullptr, EventKind::Heartbeat);
  ev.radio.radio.set("system");
  ev.classification.event_type.set("heartbeat");
  ev.classification.add_reason("periodic sensor heartbeat");
  ev.confidence = Confidence::High;
  ev.set_uint("uptime_ms", 600000);
  ev.set_uint("free_heap_bytes", 212340);
  ev.set_uint("dropped_count", 0);
  ev.set_str("active_band", "ISM433");
  ev.set_float("active_frequency_mhz", 433.92, 2);
  ev.set_bool("sequential_sweep", true);
  ev.set_bool("receive_only", true);
  char buf[kMaxLineLen];
  EncodeResult r = encode_ndjson(ev, buf, sizeof(buf));
  CHECK(r.ok);
  std::printf("NDJSON %s", buf);
  check_envelope(buf);
}


// ---------------------------------------------------------------- rx lock
static bool compile_fails(const char* defs, const char* tag) {
  const std::string src = "/tmp/krestel_lock_probe_" + std::string(tag) + ".cpp";
  {
    FILE* f = std::fopen(src.c_str(), "w");
    if (!f) return false;
    std::fprintf(f, "#include \"krestel/rx_lock.h\"\nint main() { return KRESTEL_RX_ONLY_LOCK - 1; }\n");
    std::fclose(f);
  }
  const std::string cmd = std::string(KRESTEL_TEST_CXX) + " -std=c++17 -fsyntax-only " + defs +
                          " -I" KRESTEL_TEST_INCLUDE " " + src + " >/dev/null 2>&1";
  const int rc = std::system(cmd.c_str());
  std::remove(src.c_str());
  return rc != 0;
}

static void test_rx_lock() {
  std::printf("[rx_lock]\n");
  CHECK(KRESTEL_RX_ONLY_LOCK == 1);
  CHECK(KRESTEL_ALLOW_SERIAL_COMMANDS == 0);
  CHECK(KRESTEL_ALLOW_BLE_TX == 0);
  CHECK(KRESTEL_ALLOW_SUBGHZ_TX == 0);
  CHECK(KRESTEL_BLE_ACTIVE_SCAN == 0);
  CHECK(kLockdownManifest.rx_lock);
  CHECK(kLockdownManifest.serial_rx_disabled);
  CHECK(kLockdownManifest.serial_commands_disabled);
  CHECK(!kLockdownManifest.ble_active_scan);
  CHECK(!kLockdownManifest.ble_tx_compiled);
  CHECK(!kLockdownManifest.subghz_tx_compiled);

  // The lock cannot be turned off from the command line or a prior #define.
  CHECK(!compile_fails("", "plain"));
  CHECK(!compile_fails("-DKRESTEL_RX_ONLY_LOCK=1", "one"));
  CHECK(compile_fails("-DKRESTEL_RX_ONLY_LOCK=0", "zero"));
  CHECK(compile_fails("-DKRESTEL_RX_ONLY_LOCK=2", "two"));
  CHECK(compile_fails("-DKRESTEL_ALLOW_SUBGHZ_TX=1", "subtx"));
  CHECK(compile_fails("-DKRESTEL_ALLOW_BLE_TX=1", "bletx"));
  CHECK(compile_fails("-DKRESTEL_ALLOW_SERIAL_COMMANDS=1", "serial"));
  // A command-line definition of 0 for an allow flag is harmless and still builds.
  CHECK(!compile_fails("-DKRESTEL_ALLOW_SUBGHZ_TX=0", "subtx0"));

  // Boot manifest event.
  CollectSink sink;
  SensorEvent ev;
  build_lockdown_manifest_event(ev, "rf-lock", 5);
  sink.emit(ev);
  const std::string& l = sink.lines.back();
  CHECK(l.find("\"event_kind\":\"status\"") != std::string::npos);
  CHECK(l.find("\"event_type\":\"rx_lock_manifest\"") != std::string::npos);
  CHECK(l.find("\"rx_lock\":true") != std::string::npos);
  CHECK(l.find("\"serial_rx_disabled\":true") != std::string::npos);
  CHECK(l.find("\"serial_commands_disabled\":true") != std::string::npos);
  CHECK(l.find("\"ble_active_scan\":false") != std::string::npos);
  CHECK(l.find("\"ble_tx_compiled\":false") != std::string::npos);
  CHECK(l.find("\"subghz_tx_compiled\":false") != std::string::npos);
  CHECK(l.find("\"lock_violation_count\":0") != std::string::npos);
  CHECK(!ev.measures_overflow);
  check_envelope(l);
}

// ---------------------------------------------------------------- register lockdown
static void test_register_lockdown() {
  std::printf("[cc1101 register lockdown]\n");
  auto chk = [](uint8_t hdr, const uint8_t* d, size_t n) {
    return cc1101_check_transfer(hdr, d, n);
  };
  // Every value the driver writes is allowed.
  struct W { uint8_t a, v; };
  const W driver_writes[] = {
      {0x00, 0x2E}, {0x02, 0x0D}, {0x03, 0x47}, {0x08, 0x32}, {0x0C, 0x00}, {0x10, 0x87},
      {0x11, 0x93}, {0x12, 0x30}, {0x13, 0x02}, {0x14, 0xF8}, {0x17, 0x0F}, {0x18, 0x18},
      {0x19, 0x16}, {0x1B, 0x07}, {0x1C, 0x00}, {0x1D, 0x91}, {0x23, 0xE9}, {0x24, 0x2A},
      {0x25, 0x00}, {0x26, 0x1F}, {0x0B, 0x06}, {0x0B, 0x08}, {0x2C, 0x81}, {0x2D, 0x35},
      {0x21, 0x56}, {0x2E, 0x09}, {0x0D, 0x0C}, {0x0E, 0x1D}, {0x0F, 0x8A}};
  for (const W& w : driver_writes) CHECK(chk(w.a, &w.v, 1) == Cc1101Access::Allowed);

  // MCSM1: exhaustive over all 256 values.
  for (int v = 0; v < 256; ++v) {
    const uint8_t val = static_cast<uint8_t>(v);
    const uint8_t rxoff = static_cast<uint8_t>((val >> 2) & 3);
    const uint8_t txoff = static_cast<uint8_t>(val & 3);
    const bool bad = rxoff == 1 || rxoff == 2 || txoff == 1 || txoff == 2;
    const uint8_t d = val;
    const Cc1101Access a = chk(CC1101_REG_MCSM1, &d, 1);
    CHECK(bad ? a == Cc1101Access::RejectedTxTransition : a == Cc1101Access::Allowed);
  }
  // PKTCTRL0: random TX mode (PKT_FORMAT=10) refused, others allowed.
  for (int v = 0; v < 256; ++v) {
    const uint8_t d = static_cast<uint8_t>(v);
    const bool bad = ((d >> 4) & 3) == 2;
    const Cc1101Access a = chk(CC1101_REG_PKTCTRL0, &d, 1);
    CHECK(bad ? a == Cc1101Access::RejectedTxFormat : a == Cc1101Access::Allowed);
  }
  // IOCFG*: pin signal selection cannot key TX; all values allowed.
  for (int v = 0; v < 256; ++v) {
    const uint8_t d = static_cast<uint8_t>(v);
    CHECK(chk(0x00, &d, 1) == Cc1101Access::Allowed);
    CHECK(chk(0x02, &d, 1) == Cc1101Access::Allowed);
  }
  // MDMCFG2: modulation only, all values allowed.
  for (int v = 0; v < 256; ++v) {
    const uint8_t d = static_cast<uint8_t>(v);
    CHECK(chk(0x12, &d, 1) == Cc1101Access::Allowed);
  }
  // FREND0 (PA power index) writes refused.
  { const uint8_t d = 0x10; CHECK(chk(0x22, &d, 1) == Cc1101Access::RejectedPaConfig); }
  // Test registers.
  for (int v = 0; v < 256; ++v) {
    const uint8_t d = static_cast<uint8_t>(v);
    CHECK(chk(0x29, &d, 1) == Cc1101Access::RejectedTestRegister);
    CHECK(chk(0x2B, &d, 1) == Cc1101Access::RejectedTestRegister);
    CHECK((chk(0x2A, &d, 1) == Cc1101Access::Allowed) == false);
    const bool t2 = d == 0x81 || d == 0x88;
    CHECK((chk(0x2C, &d, 1) == Cc1101Access::Allowed) == t2);
    CHECK((chk(0x2D, &d, 1) == Cc1101Access::Allowed) == (d == 0x35));
    const bool t0 = d == 0x09 || d == 0x0B;
    CHECK((chk(0x2E, &d, 1) == Cc1101Access::Allowed) == t0);
    // Reads of test registers are always fine.
    CHECK(chk(0x2C | 0x80, nullptr, 1) == Cc1101Access::Allowed);
  }
  // Burst configuration writes refused for every start address.
  for (int a = 0; a <= 0x2F; ++a) {
    const uint8_t d = 0;
    CHECK(chk(static_cast<uint8_t>(0x40 | a), &d, 1) == Cc1101Access::RejectedBurstWrite);
    CHECK(cc1101_rx_allowed(static_cast<uint8_t>(0xC0 | a)));  // burst reads still fine
  }
  // Malformed single writes.
  { const uint8_t d[2] = {0x0F, 0x0A};
    CHECK(chk(0x17, d, 2) == Cc1101Access::RejectedMalformed);
    CHECK(chk(0x17, nullptr, 0) == Cc1101Access::RejectedMalformed);
    CHECK(chk(CC1101_SRX, d, 1) == Cc1101Access::RejectedMalformed); }
  // Strobes.
  CHECK(chk(CC1101_SRX, nullptr, 0) == Cc1101Access::Allowed);
  CHECK(chk(CC1101_STX, nullptr, 0) == Cc1101Access::RejectedTxStrobe);
  CHECK(chk(CC1101_SFSTXON, nullptr, 0) == Cc1101Access::RejectedTxStrobe);
  CHECK(chk(CC1101_SFTX, nullptr, 0) == Cc1101Access::RejectedTxFlush);
  CHECK(chk(CC1101_SWOR, nullptr, 0) == Cc1101Access::RejectedNotWhitelisted);
  CHECK(chk(CC1101_SWORRST, nullptr, 0) == Cc1101Access::RejectedNotWhitelisted);
  CHECK(chk(0x3E, nullptr, 1) == Cc1101Access::RejectedPaTable);
  CHECK(chk(0x7E, nullptr, 8) == Cc1101Access::RejectedPaTable);
  CHECK(chk(0x3F, nullptr, 1) == Cc1101Access::RejectedTxFifo);
  CHECK(chk(0x7F, nullptr, 8) == Cc1101Access::RejectedTxFifo);
  CHECK(chk(0xBE, nullptr, 1) == Cc1101Access::Allowed);  // PATABLE read
}

// ---------------------------------------------------------------- lock gate
static void test_lock_gate() {
  std::printf("[Cc1101LockGate]\n");
  Cc1101LockGate gate;
  const uint8_t ok = 0x0F;
  CHECK(gate.authorize(CC1101_REG_MCSM1, &ok, 1));
  CHECK(gate.authorize(CC1101_SRX, nullptr, 0));
  CHECK(gate.lock_violation_count == 0);
  CHECK(gate.take_pending() == 0);

  const uint8_t to_tx = 0x0A;  // RXOFF_MODE = 10 (TX)
  CHECK(!gate.authorize(CC1101_REG_MCSM1, &to_tx, 1));
  CHECK(!gate.authorize(CC1101_STX, nullptr, 0));
  CHECK(!gate.authorize(0x7F, nullptr, 4));
  CHECK(gate.lock_violation_count == 3);
  CHECK(gate.last_header == 0x7F);
  CHECK(gate.last_reason == Cc1101Access::RejectedTxFifo);
  CHECK(gate.take_pending() == 3);
  CHECK(gate.take_pending() == 0);
  CHECK(gate.lock_violation_count == 3);  // total is not cleared

  CollectSink sink;
  SensorEvent ev;
  build_lock_violation_event(ev, "rf-lock", 99, gate.last_header,
                             cc1101_access_reason(gate.last_reason), gate.lock_violation_count);
  sink.emit(ev);
  const std::string& l = sink.lines.back();
  CHECK(l.find("\"event_type\":\"rx_lock_violation\"") != std::string::npos);
  CHECK(l.find("\"urgency\":\"red\"") != std::string::npos);
  CHECK(l.find("\"spi_header\":\"0x7F\"") != std::string::npos);
  CHECK(l.find("\"transfer_performed\":false") != std::string::npos);
  CHECK(l.find("\"lock_violation_count\":3") != std::string::npos);
  CHECK(!ev.measures_overflow);
  check_envelope(l);
}

// ---------------------------------------------------------------- heartbeat with lockdown
static void emit_locked_heartbeat_sample() {
  SensorEvent ev;
  ev.init(kSensorKrestelRf, "rf-1a2b3c4d", 605000, nullptr, EventKind::Heartbeat);
  ev.radio.radio.set("system");
  ev.classification.event_type.set("heartbeat");
  ev.classification.add_reason("periodic sensor heartbeat");
  ev.confidence = Confidence::High;
  // Same 23 fields main.cpp emits, in the same order.
  ev.set_uint("uptime_ms", 605000);
  ev.set_uint("heartbeat_seq", 121);
  ev.set_uint("free_heap_bytes", 212340);
  ev.set_uint("dropped_count", 0);
  ev.set_uint("dropped_bytes", 0);
  ev.set_uint("ring_depth", 0);
  ev.set_bool("cc1101_present", true);
  ev.set_uint("cc1101_rejected_spi_ops", 0);
  ev.set_str("cc1101_status", "ok");
  ev.set_str("active_band", "ISM433");
  ev.set_float("active_frequency_mhz", 433.92, 2);
  ev.set_bool("retune_pending", false);
  ev.set_uint("sweep_cycle", 4);
  ev.set_bool("sequential_sweep", true);
  ev.set_bool("simultaneous_reception", false);
  ev.set_float("noise_floor_dbm", -101.5, 1);
  ev.set_uint("subghz_bursts_total", 7);
  ev.set_str("ble_status", "ok");
  ev.set_bool("ble_passive_scan", true);
  ev.set_uint("ble_advertisements", 312);
  ev.set_uint("ble_tracked", 20);
  ev.set_uint("ble_queue_dropped", 0);
  ev.set_bool("receive_only", true);
  const LockdownCounters counters{0, 0};
  add_lockdown_fields(ev, &counters);
  CHECK(!ev.measures_overflow);
  CHECK(ev.measure_count == 32);
  char buf[kMaxLineLen];
  EncodeResult r = encode_ndjson(ev, buf, sizeof(buf));
  CHECK(r.ok);
  CHECK(!r.truncated);
  const std::string l(buf);
  for (const char* k : {"ble_queue_dropped", "receive_only", "rx_lock", "serial_rx_disabled",
                        "ble_active_scan", "subghz_tx_compiled", "lock_violation_count",
                        "inbound_bytes_ignored"})
    CHECK(has_key(l, k));
  std::printf("NDJSON %s", buf);
  check_envelope(buf);
}

int main() {
  test_guard();
  test_rx_lock();
  test_register_lockdown();
  test_lock_gate();
  test_encoder();
  test_ring();
  test_subghz();
  test_ble();
  emit_heartbeat_sample();
  emit_locked_heartbeat_sample();
  std::printf("checks=%d failures=%d\n", g_checks, g_fail);
  return g_fail == 0 ? 0 : 1;
}
