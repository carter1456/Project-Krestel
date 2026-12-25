#pragma once
// CC1101 SPI driver for ESP32-S3 — RECEIVE ONLY.
// Every SPI header byte is checked by cc1101_rx_guard before it reaches the bus.
// There is no transmit path in this driver.
// LOCKDOWN: the SPIClass object is private and every transfer is authorized by
// Cc1101LockGate (header whitelist + register value policy) before it reaches
// the bus. No method transmits, keys a carrier, replays, or configures the PA.
#if defined(ARDUINO)

#include <Arduino.h>
#include <SPI.h>

#include <cstddef>

#include "krestel/cc1101_rx_guard.h"
#include "krestel/subghz_detector.h"

namespace krestel {

struct Cc1101Pins {
  int8_t sck;
  int8_t miso;
  int8_t mosi;
  int8_t csn;
  int8_t gdo0;
  int8_t gdo2;
};

// BENCH-VERIFY: default pins for ESP32-S3 SuperMini. Check against your board's
// silkscreen; GPIO33-37 may be used by octal PSRAM on some S3 modules (not on
// the typical SuperMini with 4 MB quad flash).
constexpr Cc1101Pins kDefaultCc1101Pins = {12, 13, 11, 10, 9, 8};

class Cc1101Rx {
 public:
  explicit Cc1101Rx(const Cc1101Pins& pins = kDefaultCc1101Pins) : pins_(pins) {}

  // Resets and configures asynchronous serial RX (OOK) with GDO0 as data output.
  bool begin();
  // Retunes and re-enters RX. band is a SubGhzBand index.
  bool tune(uint8_t band);
  // RSSI in dBm (converted from the RSSI status register).
  float read_rssi_dbm();
  uint8_t marc_state();
  uint8_t part_num();
  uint8_t version();

  uint32_t rejected_spi_ops() const { return gate_.lock_violation_count; }
  uint32_t lock_violation_count() const { return gate_.lock_violation_count; }
  // Pending refused operations since the last call (clears the pending count).
  uint32_t take_lock_violations(uint8_t& header, Cc1101Access& reason) {
    header = gate_.last_header;
    reason = gate_.last_reason;
    return gate_.take_pending();
  }
  bool present() const { return present_; }

  // GDO0 edge capture for OOK/ASK pulse timing (ISR-safe ring).
  void enable_edge_capture(bool on);
  // Copies captured pulse widths (us) since last call; returns count.
  size_t take_pulses(uint16_t* out, size_t cap);

 private:
  bool spi_guarded(uint8_t header, const uint8_t* tx, size_t tx_len, uint8_t* rx);
  bool strobe(uint8_t s);
  bool write_reg(uint8_t addr, uint8_t val);
  uint8_t read_reg(uint8_t addr);
  uint8_t read_status(uint8_t addr);
  void select() { digitalWrite(pins_.csn, LOW); }
  void deselect() { digitalWrite(pins_.csn, HIGH); }

  Cc1101Pins pins_;
  SPIClass spi_{FSPI};
  Cc1101LockGate gate_;
  bool present_ = false;
};

}  // namespace krestel

#endif  // ARDUINO
