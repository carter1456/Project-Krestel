#pragma once
// Project Krestel — non-overridable receive-only build lock.
//
// This header is the single source of truth for the "listen only" policy of
// krestel-rf. It must be included (directly or through cc1101_rx_guard.h) by
// every translation unit that talks to a radio.
//
// Guarantees enforced at compile time:
//   * KRESTEL_RX_ONLY_LOCK is always 1. Passing -DKRESTEL_RX_ONLY_LOCK=0 (or any
//     other value) on the command line, or defining it differently before this
//     header, stops the build with #error.
//   * No transmit feature flag may be enabled: Sub-GHz TX, BLE advertising /
//     connections, and a USB serial command interface are all forced to 0.
//   * The LockdownManifest below describes the locked build and is reported in
//     the boot status event and every heartbeat, so the Orbic daemon and the
//     dashboard can verify that the attached sensor runs a locked RX-only build.
//
// Honest limit: compile-time locks stop bugs, flipped flags, and casual edits to
// this source tree. They cannot stop someone with physical access from erasing
// the chip and flashing unrelated firmware. See docs/security-lockdowns.md.

#include <cstdint>

#include "krestel/event_types.h"

// ---------------------------------------------------------------- lock flag
#if defined(KRESTEL_RX_ONLY_LOCK)
#  if (KRESTEL_RX_ONLY_LOCK + 0) != 1
#    error "Project Krestel: KRESTEL_RX_ONLY_LOCK is non-overridable and must be 1 (receive-only build)."
#  endif
// Drop any command-line definition so the value below is the only definition.
#  undef KRESTEL_RX_ONLY_LOCK
#endif
#define KRESTEL_RX_ONLY_LOCK 1

// ---------------------------------------------------------------- feature flags (all forced off)
#if defined(KRESTEL_ALLOW_SUBGHZ_TX) && ((KRESTEL_ALLOW_SUBGHZ_TX + 0) != 0)
#  error "Project Krestel: Sub-GHz transmit is permanently disabled (KRESTEL_ALLOW_SUBGHZ_TX must be 0)."
#endif
#if defined(KRESTEL_ALLOW_BLE_TX) && ((KRESTEL_ALLOW_BLE_TX + 0) != 0)
#  error "Project Krestel: BLE advertising/connections are permanently disabled (KRESTEL_ALLOW_BLE_TX must be 0)."
#endif
#if defined(KRESTEL_ALLOW_SERIAL_COMMANDS) && ((KRESTEL_ALLOW_SERIAL_COMMANDS + 0) != 0)
#  error "Project Krestel: USB serial command interface is permanently disabled (KRESTEL_ALLOW_SERIAL_COMMANDS must be 0)."
#endif
#ifdef KRESTEL_ALLOW_SUBGHZ_TX
#  undef KRESTEL_ALLOW_SUBGHZ_TX
#endif
#ifdef KRESTEL_ALLOW_BLE_TX
#  undef KRESTEL_ALLOW_BLE_TX
#endif
#ifdef KRESTEL_ALLOW_SERIAL_COMMANDS
#  undef KRESTEL_ALLOW_SERIAL_COMMANDS
#endif
#define KRESTEL_ALLOW_SUBGHZ_TX 0
#define KRESTEL_ALLOW_BLE_TX 0
#define KRESTEL_ALLOW_SERIAL_COMMANDS 0

// BLE scan mode is a literal, not a flag: passive observer only.
#define KRESTEL_BLE_ACTIVE_SCAN 0

static_assert(KRESTEL_RX_ONLY_LOCK == 1, "RX-only lock must be enabled");
static_assert(KRESTEL_ALLOW_SUBGHZ_TX == 0, "Sub-GHz TX must not be compiled");
static_assert(KRESTEL_ALLOW_BLE_TX == 0, "BLE TX must not be compiled");
static_assert(KRESTEL_ALLOW_SERIAL_COMMANDS == 0, "serial command interface must not be compiled");
static_assert(KRESTEL_BLE_ACTIVE_SCAN == 0, "BLE scanning must stay passive");

namespace krestel {

// Bumped whenever the lockdown policy itself changes.
constexpr const char* kLockdownPolicyVersion = "rx-lock-1";

struct LockdownManifest {
  bool rx_lock;                   // always true
  bool serial_commands_disabled;  // no inbound command parser exists
  bool serial_rx_disabled;        // inbound USB bytes are drained and ignored
  bool ble_active_scan;           // always false (passive observer)
  bool ble_tx_compiled;           // always false (no advertising/GATT/connect)
  bool subghz_tx_compiled;        // always false (no CC1101 transmit path)
};

constexpr LockdownManifest kLockdownManifest = {
    KRESTEL_RX_ONLY_LOCK == 1,
    KRESTEL_ALLOW_SERIAL_COMMANDS == 0,
    true,
    KRESTEL_BLE_ACTIVE_SCAN != 0,
    KRESTEL_ALLOW_BLE_TX != 0,
    KRESTEL_ALLOW_SUBGHZ_TX != 0,
};

static_assert(kLockdownManifest.rx_lock, "manifest: rx_lock");
static_assert(kLockdownManifest.serial_commands_disabled, "manifest: serial commands");
static_assert(!kLockdownManifest.ble_active_scan, "manifest: passive BLE");
static_assert(!kLockdownManifest.ble_tx_compiled, "manifest: no BLE TX");
static_assert(!kLockdownManifest.subghz_tx_compiled, "manifest: no Sub-GHz TX");

// Runtime lockdown counters, reported in heartbeats.
struct LockdownCounters {
  uint32_t lock_violation_count;    // CC1101 SPI ops refused by the guard
  uint32_t inbound_bytes_ignored;   // USB bytes received and discarded
};

// Adds the manifest fields (and, if counters != nullptr, the counters) to an
// event's measurements. Additive optional keys: schema stays v1.0.
void add_lockdown_fields(SensorEvent& ev, const LockdownCounters* counters);

// One-time boot "status" event (event_type "rx_lock_manifest", green).
void build_lockdown_manifest_event(SensorEvent& ev, const char* session, uint64_t mono_ms);

// High-urgency fault event for a refused radio operation
// (event_type "rx_lock_violation", red urgency / high confidence).
void build_lock_violation_event(SensorEvent& ev, const char* session, uint64_t mono_ms,
                                uint8_t spi_header, const char* reason,
                                uint32_t lock_violation_count);

}  // namespace krestel
