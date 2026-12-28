#if defined(ARDUINO)
#include "ble_scanner.h"

#include "krestel/rx_lock.h"

#include <NimBLEDevice.h>

#include <cstring>
#include <atomic>

namespace krestel {

namespace {
BleAdvCallback g_cb = nullptr;
std::atomic<uint32_t> g_received{0};

BleAddrType classify_addr(const NimBLEAddress& a) {
  const uint8_t t = a.getType();
  // BLE spec: random address subtype is in the two MSBs of the 48-bit address.
  const uint8_t* v = a.getNative();  // little-endian (NimBLE-Arduino 1.4.x API)
  const uint8_t msb = v[5] >> 6;
  if (t == 0) return BleAddrType::Public;
  if (t == 1) {
    if (msb == 0x3) return BleAddrType::RandomStatic;
    if (msb == 0x1) return BleAddrType::ResolvablePrivate;
    if (msb == 0x0) return BleAddrType::NonResolvablePrivate;
  }
  return BleAddrType::Unknown;
}

class ScanCallbacks : public NimBLEAdvertisedDeviceCallbacks {
  void onResult(NimBLEAdvertisedDevice* dev) override {
    if (g_cb == nullptr || dev == nullptr) return;
    g_received.fetch_add(1, std::memory_order_relaxed);
    BleAdvertisement adv;
    std::memset(&adv, 0, sizeof(adv));
    const NimBLEAddress& addr = dev->getAddress();
    const uint8_t* v = addr.getNative();
    for (int i = 0; i < 6; ++i) adv.addr[i] = v[5 - i];  // store MSB first
    adv.addr_type = classify_addr(addr);
    adv.rssi_dbm = static_cast<int8_t>(dev->getRSSI());
    adv.connectable = dev->isConnectable();
    if (dev->haveManufacturerData()) {
      const std::string md = dev->getManufacturerData();
      if (md.size() >= 2) {
        adv.has_mfg = true;
        adv.company_id = static_cast<uint16_t>(static_cast<uint8_t>(md[0]) |
                                               (static_cast<uint8_t>(md[1]) << 8));
        size_t n = md.size() - 2;
        if (n > kBleMaxMfgData) n = kBleMaxMfgData;
        std::memcpy(adv.mfg_data, md.data() + 2, n);
        adv.mfg_len = static_cast<uint8_t>(n);
      }
    }
    if (dev->haveName()) {
      const std::string nm = dev->getName();
      size_t n = nm.size() < kBleMaxName ? nm.size() : kBleMaxName;
      std::memcpy(adv.name, nm.data(), n);
      adv.name[n] = '\0';
    }
    const uint64_t mono = static_cast<uint64_t>(esp_timer_get_time() / 1000);
    g_cb(mono, adv);
  }
};

ScanCallbacks g_scan_cb;
}  // namespace

uint32_t BlePassiveScanner::received() const { return g_received.load(std::memory_order_relaxed); }

bool BlePassiveScanner::begin(BleAdvCallback cb) {
  g_cb = cb;
  NimBLEDevice::init("");
  NimBLEScan* scan = NimBLEDevice::getScan();
  scan->setAdvertisedDeviceCallbacks(&g_scan_cb, true /* wantDuplicates */);
  // LOCKDOWN: literal false, not a variable or build flag. Passive observer:
  // no SCAN_REQ is ever sent. This file contains no advertising, GATT server,
  // client connection, or characteristic write calls.
  scan->setActiveScan(false);
  scan->setInterval(100);
  scan->setWindow(90);
  scan->setMaxResults(0);  // do not store results; stream via callback
  running_ = scan->start(0, nullptr, false);
  return running_;
}


}  // namespace krestel
#endif  // ARDUINO
