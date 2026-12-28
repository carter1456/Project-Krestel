// krestel-rf — ESP32-S3 SuperMini + CC1101 receive-only firmware.
// Emits NDJSON schema 1.0 lines over USB-CDC serial (/dev/ttyACM0 on the host).
// Strictly passive: CC1101 RX only (guarded), BLE passive scan only.
// LOCKDOWN: USB-CDC is one-way telemetry OUT. There is no command parser; any
// inbound bytes are read and discarded without changing any state, and counted
// as inbound_bytes_ignored so the host can see if something tried to talk to us.
#if defined(ARDUINO)

#include <Arduino.h>
#include <atomic>

#include "hal/ble_scanner.h"
#include "hal/cc1101_driver.h"
#include "krestel/ble_tracker.h"
#include "krestel/ndjson_encoder.h"
#include "krestel/ring_buffer.h"
#include "krestel/rx_lock.h"
#include "krestel/subghz_detector.h"

using namespace krestel;

namespace {

constexpr uint32_t kHeartbeatPeriodMs = 5000;
constexpr uint32_t kRssiSamplePeriodUs = 1000;

NdjsonRingBuffer<24, kMaxLineLen, std::atomic<uint32_t>> g_ring;

struct RingSink : EventSink {
  char line[kMaxLineLen];
  void emit(const SensorEvent& ev) override {
    const EncodeResult r = encode_ndjson(ev, line, sizeof(line));
    if (r.ok) g_ring.push(line, r.length);
  }
};

// BLE advertisements arrive on the NimBLE host task; queue them for the loop.
struct BleQueue {
  static constexpr size_t kCap = 32;
  BleAdvertisement items[kCap];
  uint64_t times[kCap];
  volatile size_t head = 0;
  volatile size_t tail = 0;
  volatile uint32_t dropped = 0;
  portMUX_TYPE mux = portMUX_INITIALIZER_UNLOCKED;
};
BleQueue g_bleq;

RingSink g_sink;
Cc1101Rx g_cc1101;
BlePassiveScanner g_ble_scanner;
SubGhzConfig g_sub_cfg;
BleConfig g_ble_cfg;
SubGhzDetector* g_sub = nullptr;
BleTracker* g_ble = nullptr;
bool g_cc1101_ready = false;

char g_session[kSessionIdLen];
uint64_t g_last_hb_ms = 0;
uint32_t g_hb_seq = 0;
uint64_t g_last_rssi_us = 0;
uint32_t g_inbound_ignored = 0;
constexpr int kMaxInboundDrainPerLoop = 256;

uint64_t mono_ms() { return static_cast<uint64_t>(esp_timer_get_time() / 1000); }

void on_ble_adv(uint64_t t, const BleAdvertisement& adv) {
  portENTER_CRITICAL(&g_bleq.mux);
  const size_t next = (g_bleq.head + 1) % BleQueue::kCap;
  if (next == g_bleq.tail) {
    ++g_bleq.dropped;
  } else {
    g_bleq.items[g_bleq.head] = adv;
    g_bleq.times[g_bleq.head] = t;
    g_bleq.head = next;
  }
  portEXIT_CRITICAL(&g_bleq.mux);
}

bool pop_ble(uint64_t& t, BleAdvertisement& adv) {
  bool ok = false;
  portENTER_CRITICAL(&g_bleq.mux);
  if (g_bleq.tail != g_bleq.head) {
    adv = g_bleq.items[g_bleq.tail];
    t = g_bleq.times[g_bleq.tail];
    g_bleq.tail = (g_bleq.tail + 1) % BleQueue::kCap;
    ok = true;
  }
  portEXIT_CRITICAL(&g_bleq.mux);
  return ok;
}

uint32_t ble_queue_dropped() {
  portENTER_CRITICAL(&g_bleq.mux);
  const uint32_t dropped = g_bleq.dropped;
  portEXIT_CRITICAL(&g_bleq.mux);
  return dropped;
}

void emit_heartbeat(uint64_t now) {
  SensorEvent ev;
  // No wall clock source on the ESP32-S3 until kresteld syncs time => null.
  ev.init(kSensorKrestelRf, g_session, now, nullptr, EventKind::Heartbeat);
  ev.radio.radio.set("system");
  ev.classification.event_type.set("heartbeat");
  ev.classification.urgency = Urgency::Green;
  ev.classification.add_reason("periodic sensor heartbeat");
  ev.confidence = Confidence::High;
  ev.set_uint("uptime_ms", now);
  ev.set_uint("heartbeat_seq", ++g_hb_seq);
  ev.set_uint("free_heap_bytes", ESP.getFreeHeap());
  ev.set_uint("dropped_count", g_ring.dropped_count());
  ev.set_uint("dropped_bytes", g_ring.dropped_bytes());
  ev.set_uint("ring_depth", g_ring.size());
  ev.set_bool("cc1101_present", g_cc1101.present());
  ev.set_uint("cc1101_rejected_spi_ops", g_cc1101.rejected_spi_ops());
  ev.set_str("cc1101_status", g_cc1101.present() ? "ok" : "missing");
  if (g_cc1101_ready) {
    const uint8_t band = g_sub->current_band();
    ev.set_str("active_band", kSubGhzBandName[band]);
    ev.set_float("active_frequency_mhz", kSubGhzFreqMhz[band], 2);
    ev.set_bool("retune_pending", g_sub->retune_pending());
    ev.set_uint("sweep_cycle", g_sub->sweep_cycle());
    ev.set_bool("sequential_sweep", true);
    ev.set_bool("simultaneous_reception", false);
    ev.set_float("noise_floor_dbm", g_sub->noise_floor_dbm(band), 1);
    ev.set_uint("subghz_bursts_total", g_sub->bursts_total());
  } else {
    ev.set_str("active_band", "unavailable");
    ev.set_null("active_frequency_mhz");
    ev.set_bool("retune_pending", false);
    ev.set_uint("sweep_cycle", 0);
    ev.set_bool("sequential_sweep", false);
    ev.set_bool("simultaneous_reception", false);
    ev.set_null("noise_floor_dbm");
    ev.set_uint("subghz_bursts_total", 0);
  }
  ev.set_str("ble_status", g_ble_scanner.running() ? "ok" : "stopped");
  ev.set_bool("ble_passive_scan", true);
  ev.set_uint("ble_advertisements", g_ble->total_advertisements());
  ev.set_uint("ble_tracked", g_ble->tracked_count());
  ev.set_uint("ble_queue_dropped", ble_queue_dropped());
  ev.set_bool("receive_only", true);
  const LockdownCounters counters{g_cc1101.lock_violation_count(), g_inbound_ignored};
  add_lockdown_fields(ev, &counters);
  g_sink.emit(ev);
}

void emit_subghz_unavailable(uint64_t now) {
  SensorEvent ev;
  ev.init(kSensorCc1101, g_session, now, nullptr, EventKind::Observation);
  ev.radio.radio.set("subghz");
  ev.classification.event_type.set("subghz_sensor_unavailable");
  ev.classification.urgency = Urgency::Orange;
  ev.classification.basis = EvidenceBasis::Observed;
  ev.classification.add_reason("CC1101 identity probe failed; Sub-GHz acquisition is disabled rather than reporting untrusted RSSI data");
  ev.confidence = Confidence::Low;
  g_sink.emit(ev);
}

void emit_boot_manifest(uint64_t now) {
  SensorEvent ev;
  build_lockdown_manifest_event(ev, g_session, now);
  g_sink.emit(ev);
}

// Refused CC1101 operations become high-urgency fault events.
void report_lock_violations(uint64_t now) {
  uint8_t header = 0;
  Cc1101Access reason = Cc1101Access::Allowed;
  if (g_cc1101.take_lock_violations(header, reason) == 0) return;
  SensorEvent ev;
  build_lock_violation_event(ev, g_session, now, header, cc1101_access_reason(reason),
                             g_cc1101.lock_violation_count());
  g_sink.emit(ev);
}

// One-way USB link: discard inbound bytes. Nothing is parsed, buffered for
// interpretation, or allowed to change state. Bounded per loop so a flood of
// inbound bytes cannot starve detection.
// BENCH-VERIFY: confirm HWCDC available()/read() returns and clears host-sent
// bytes on the ESP32-S3 USB-Serial-JTAG / USB-OTG CDC implementation in use.
void drain_inbound_serial() {
  for (int i = 0; i < kMaxInboundDrainPerLoop && Serial.available() > 0; ++i) {
    if (Serial.read() < 0) break;
    if (g_inbound_ignored != 0xFFFFFFFFu) ++g_inbound_ignored;
  }
}

// Non-blocking flush: write only what fits in the USB-CDC TX buffer.
void flush_serial() {
  size_t len = 0;
  const char* line = g_ring.peek(&len);
  while (line != nullptr) {
    const int avail = Serial.availableForWrite();
    if (avail < static_cast<int>(len)) break;
    Serial.write(reinterpret_cast<const uint8_t*>(line), len);
    g_ring.discard_front();
    line = g_ring.peek(&len);
  }
}

}  // namespace

void setup() {
  Serial.begin(115200);
  std::snprintf(g_session, sizeof(g_session), "rf-%08lx",
                static_cast<unsigned long>(esp_random()));

  static SubGhzDetector sub(g_sub_cfg, g_session);
  static BleTracker ble(g_ble_cfg, g_session);
  g_sub = &sub;
  g_ble = &ble;

  g_cc1101_ready = g_cc1101.begin();
  if (g_cc1101_ready) {
    g_cc1101.enable_edge_capture(true);
    g_sub->start(mono_ms(), g_sink);
  } else {
    emit_subghz_unavailable(mono_ms());
  }
  g_ble_scanner.begin(on_ble_adv);
  emit_boot_manifest(mono_ms());
}

void loop() {
  const uint64_t now = mono_ms();

  // Do not run the Sub-GHz detector against an absent CC1101. A floating
  // MISO line can return plausible-looking RSSI bytes and create false events.
  if (g_cc1101_ready) {
    // Sequential sweep handshake.
    if (g_sub->retune_pending()) {
      if (g_cc1101.tune(g_sub->requested_band())) {
        g_sub->confirm_tuned(mono_ms(), g_sink);
      }
    }
    g_sub->tick(now, g_sink);

    const uint64_t us = static_cast<uint64_t>(esp_timer_get_time());
    if (us - g_last_rssi_us >= kRssiSamplePeriodUs) {
      g_last_rssi_us = us;
      uint16_t pulses[64];
      const size_t np = g_cc1101.take_pulses(pulses, 64);
      const uint32_t fp = subghz_timing_fingerprint(pulses, np);
      const Modulation mod = np >= 2 ? Modulation::Ook : Modulation::Unknown;
      g_sub->on_rssi(now, g_cc1101.read_rssi_dbm(), mod, fp, g_sink);
    }
  }

  uint64_t t;
  BleAdvertisement adv;
  for (int i = 0; i < 8 && pop_ble(t, adv); ++i) g_ble->on_advertisement(t, adv, g_sink);

  if (now - g_last_hb_ms >= kHeartbeatPeriodMs) {
    g_last_hb_ms = now;
    emit_heartbeat(now);
  }

  report_lock_violations(now);
  drain_inbound_serial();

  flush_serial();
  delay(1);
}

#endif  // ARDUINO
