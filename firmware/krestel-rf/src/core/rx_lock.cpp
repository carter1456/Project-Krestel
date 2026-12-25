#include "krestel/rx_lock.h"
#include "krestel/cc1101_rx_guard.h"

#include <cstdio>

namespace krestel {

const char* cc1101_access_reason(Cc1101Access a) {
  switch (a) {
    case Cc1101Access::Allowed: return "allowed";
    case Cc1101Access::RejectedTxStrobe: return "transmit strobe refused (STX/SFSTXON)";
    case Cc1101Access::RejectedTxFifo: return "TX FIFO write refused";
    case Cc1101Access::RejectedTxFlush: return "SFTX refused";
    case Cc1101Access::RejectedPaTable: return "PATABLE write refused";
    case Cc1101Access::RejectedBurstWrite: return "configuration burst write refused";
    case Cc1101Access::RejectedTxTransition: return "MCSM1 TX/FSTXON state transition refused";
    case Cc1101Access::RejectedTxFormat: return "PKTCTRL0 random TX mode refused";
    case Cc1101Access::RejectedPaConfig: return "FREND0 PA power write refused";
    case Cc1101Access::RejectedTestRegister: return "test register write outside RX allowlist";
    case Cc1101Access::RejectedMalformed: return "malformed SPI transfer refused";
    case Cc1101Access::RejectedNotWhitelisted: return "SPI header not on receive-only whitelist";
  }
  return "refused";
}

void add_lockdown_fields(SensorEvent& ev, const LockdownCounters* counters) {
  ev.set_bool("rx_lock", kLockdownManifest.rx_lock);
  ev.set_str("rx_lock_policy", kLockdownPolicyVersion);
  ev.set_bool("serial_commands_disabled", kLockdownManifest.serial_commands_disabled);
  ev.set_bool("serial_rx_disabled", kLockdownManifest.serial_rx_disabled);
  ev.set_bool("ble_active_scan", kLockdownManifest.ble_active_scan);
  ev.set_bool("ble_tx_compiled", kLockdownManifest.ble_tx_compiled);
  ev.set_bool("subghz_tx_compiled", kLockdownManifest.subghz_tx_compiled);
  if (counters != nullptr) {
    ev.set_uint("lock_violation_count", counters->lock_violation_count);
    ev.set_uint("inbound_bytes_ignored", counters->inbound_bytes_ignored);
  }
}

void build_lockdown_manifest_event(SensorEvent& ev, const char* session, uint64_t mono_ms) {
  ev.init(kSensorKrestelRf, session, mono_ms, nullptr, EventKind::Status);
  ev.radio.radio.set("system");
  ev.classification.event_type.set("rx_lock_manifest");
  ev.classification.urgency = Urgency::Green;
  ev.classification.basis = EvidenceBasis::Observed;
  ev.classification.add_reason("boot: sensor firmware compiled with non-overridable receive-only lock");
  ev.confidence = Confidence::High;
  const LockdownCounters zero{0, 0};
  add_lockdown_fields(ev, &zero);
}

void build_lock_violation_event(SensorEvent& ev, const char* session, uint64_t mono_ms,
                                uint8_t spi_header, const char* reason,
                                uint32_t lock_violation_count) {
  ev.init(kSensorCc1101, session, mono_ms, nullptr, EventKind::Status);
  ev.radio.radio.set("subghz");
  ev.classification.event_type.set("rx_lock_violation");
  ev.classification.urgency = Urgency::Red;
  ev.classification.basis = EvidenceBasis::Observed;
  ev.classification.add_reason("receive-only guard refused a CC1101 SPI operation; nothing was sent to the radio");
  if (reason != nullptr) ev.classification.add_reason(reason);
  ev.classification.add_reason("possible firmware fault or tampering attempt; investigate");
  ev.confidence = Confidence::High;
  char hex[5];
  std::snprintf(hex, sizeof(hex), "0x%02X", static_cast<unsigned>(spi_header));
  ev.set_str("spi_header", hex);
  ev.set_uint("lock_violation_count", lock_violation_count);
  ev.set_bool("transfer_performed", false);
  ev.set_bool("rx_lock", kLockdownManifest.rx_lock);
}

}  // namespace krestel
