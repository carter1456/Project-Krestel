#pragma once
// Passive BLE GAP observer using NimBLE-Arduino.
// Active scanning is disabled (setActiveScan(false)): the scanner never sends
// SCAN_REQ and never connects. The value is a
// hard-coded literal; there is no advertising, GATT server, or connection code.
#if defined(ARDUINO)

#include "krestel/ble_tracker.h"

namespace krestel {

using BleAdvCallback = void (*)(uint64_t monotonic_ms, const BleAdvertisement& adv);

class BlePassiveScanner {
 public:
  bool begin(BleAdvCallback cb);
  bool running() const { return running_; }
  uint32_t received() const;

 private:
  bool running_ = false;
};

}  // namespace krestel

#endif  // ARDUINO
