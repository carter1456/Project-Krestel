#pragma once
// CC1101 receive-only guard.
//
// Every SPI transfer sent to the CC1101 by krestel-rf must pass through
// cc1101_check_transfer(). The guard is a strict whitelist on the header byte
// AND, for configuration writes, on the register value:
//
// Header byte (bit7 = READ, bit6 = BURST, bits5:0 = address/strobe):
//   * configuration registers 0x00-0x2D: single/burst read; SINGLE write only
//   * test registers 0x2E/0x2F (TEST0/TEST1): read; SINGLE write only
//   * PATABLE (0x3E): READ ONLY
//   * RX FIFO (0x3F read => 0xBF / 0xFF): read only
//   * status registers 0x30-0x3D with read bit: read only (they are strobes otherwise)
//   * command strobes: SRES, SRX, SIDLE, SFRX, SCAL, SNOP, SXOFF, SPWD only
// Explicitly refused: STX (0x35), SFSTXON (0x31), SWOR (0x38, unused duty-cycled
// mode), SWORRST (0x3C), SFTX (0x3B), every TX FIFO access (0x3F single write,
// 0x7F burst write), PATABLE writes (0x3E / 0x7E), and every configuration
// BURST write (0x40-0x6F): the driver never uses bursts, and refusing them means
// no guarded register can be reached through a multi-register burst.
//
// Register values (single writes only; TI CC1101 datasheet SWRS061 register map):
//   * MCSM1 (0x17): RXOFF_MODE (bits 3:2) and TXOFF_MODE (bits 1:0) may only be
//     00 (IDLE) or 11 (RX). 01 = FSTXON and 10 = TX would move the radio toward
//     transmit after RX/TX ends. CCA_MODE (bits 5:4) is unrestricted.
//   * PKTCTRL0 (0x08): PKT_FORMAT (bits 5:4) 10 = "Random TX mode" is refused.
//     00 normal FIFO, 01 synchronous serial, 11 asynchronous serial (used here).
//   * IOCFG0/1/2 (0x02/0x01/0x00): GDO pin signal selection only (datasheet
//     Table 41). No GDO setting can key the transmitter, so any value is allowed.
//     0x0D (serial data output, used on GDO0) and 0x2E (Hi-Z, used on GDO2) pass.
//   * MDMCFG2 (0x12): no bit selects TX; modulation/sync settings only. Any value
//     allowed. (Unmodulated carrier still requires entering TX, which is blocked.)
//   * FREND0 (0x22): PA_POWER (bits 2:0) selects the PATABLE entry. Writes refused.
//   * FSTEST (0x29), PTEST (0x2A), AGCTEST (0x2B), TEST2/1/0 production test
//     registers (0x2C/0x2D/0x2E): writes refused EXCEPT the exact SmartRF RX
//     calibration values this firmware uses (TEST2 0x81/0x88, TEST1 0x35,
//     TEST0 0x09/0x0B). BENCH-VERIFY: if a module needs different RX calibration
//     values, add them to kRxTestAllowlist deliberately.
//
// Reads are never restricted beyond the header whitelist.

#include <cstddef>
#include <cstdint>

#include "krestel/rx_lock.h"

namespace krestel {

// Command strobes
constexpr uint8_t CC1101_SRES = 0x30;
constexpr uint8_t CC1101_SFSTXON = 0x31;
constexpr uint8_t CC1101_SXOFF = 0x32;
constexpr uint8_t CC1101_SCAL = 0x33;
constexpr uint8_t CC1101_SRX = 0x34;
constexpr uint8_t CC1101_STX = 0x35;
constexpr uint8_t CC1101_SIDLE = 0x36;
constexpr uint8_t CC1101_SWOR = 0x38;
constexpr uint8_t CC1101_SPWD = 0x39;
constexpr uint8_t CC1101_SFRX = 0x3A;
constexpr uint8_t CC1101_SFTX = 0x3B;
constexpr uint8_t CC1101_SWORRST = 0x3C;
constexpr uint8_t CC1101_SNOP = 0x3D;

// FIFO / table addresses
constexpr uint8_t CC1101_PATABLE = 0x3E;
constexpr uint8_t CC1101_FIFO = 0x3F;
constexpr uint8_t CC1101_WRITE_BURST = 0x40;
constexpr uint8_t CC1101_READ_SINGLE = 0x80;
constexpr uint8_t CC1101_READ_BURST = 0xC0;

constexpr uint8_t CC1101_TXFIFO_SINGLE_WRITE = CC1101_FIFO;                 // 0x3F
constexpr uint8_t CC1101_TXFIFO_BURST_WRITE = CC1101_FIFO | CC1101_WRITE_BURST;  // 0x7F
constexpr uint8_t CC1101_RXFIFO_SINGLE_READ = CC1101_FIFO | CC1101_READ_SINGLE;  // 0xBF
constexpr uint8_t CC1101_RXFIFO_BURST_READ = CC1101_FIFO | CC1101_READ_BURST;    // 0xFF

// Configuration registers touched by the value policy
constexpr uint8_t CC1101_REG_IOCFG2 = 0x00;
constexpr uint8_t CC1101_REG_IOCFG1 = 0x01;
constexpr uint8_t CC1101_REG_IOCFG0 = 0x02;
constexpr uint8_t CC1101_REG_PKTCTRL0 = 0x08;
constexpr uint8_t CC1101_REG_MCSM1 = 0x17;
constexpr uint8_t CC1101_REG_FREND0 = 0x22;
constexpr uint8_t CC1101_REG_FSTEST = 0x29;
constexpr uint8_t CC1101_REG_PTEST = 0x2A;
constexpr uint8_t CC1101_REG_AGCTEST = 0x2B;
constexpr uint8_t CC1101_REG_TEST2 = 0x2C;
constexpr uint8_t CC1101_REG_TEST1 = 0x2D;
constexpr uint8_t CC1101_REG_TEST0 = 0x2E;

enum class Cc1101Access : uint8_t {
  Allowed = 0,
  RejectedTxStrobe,        // STX / SFSTXON
  RejectedTxFifo,          // TX FIFO write (single or burst)
  RejectedTxFlush,         // SFTX
  RejectedPaTable,         // PATABLE write
  RejectedBurstWrite,      // configuration burst write
  RejectedTxTransition,    // MCSM1 RXOFF/TXOFF mode toward TX/FSTXON
  RejectedTxFormat,        // PKTCTRL0 random TX mode
  RejectedPaConfig,        // FREND0 write
  RejectedTestRegister,    // production test register write outside RX allowlist
  RejectedMalformed,       // wrong number of data bytes for the access
  RejectedNotWhitelisted
};

constexpr bool cc1101_access_allowed(Cc1101Access a) { return a == Cc1101Access::Allowed; }

const char* cc1101_access_reason(Cc1101Access a);

// Header-only classification (kept for compatibility and strobe checks).
constexpr Cc1101Access cc1101_classify(uint8_t header) {
  const uint8_t addr = static_cast<uint8_t>(header & 0x3F);
  const bool read = (header & 0x80) != 0;
  const bool burst = (header & 0x40) != 0;

  if (addr <= 0x2F) {  // config + test registers
    if (read || !burst) return Cc1101Access::Allowed;
    return Cc1101Access::RejectedBurstWrite;
  }
  if (addr == CC1101_PATABLE) {
    return read ? Cc1101Access::Allowed : Cc1101Access::RejectedPaTable;
  }
  if (addr == CC1101_FIFO) {
    if (read) return Cc1101Access::Allowed;  // RX FIFO read
    return Cc1101Access::RejectedTxFifo;
  }
  // 0x30-0x3D
  if (read) return Cc1101Access::Allowed;  // status register read (burst bit ignored by chip)
  if (burst) return Cc1101Access::RejectedNotWhitelisted;
  switch (addr) {
    case CC1101_SRES:
    case CC1101_SXOFF:
    case CC1101_SCAL:
    case CC1101_SRX:
    case CC1101_SIDLE:
    case CC1101_SPWD:
    case CC1101_SFRX:
    case CC1101_SNOP:
      return Cc1101Access::Allowed;
    case CC1101_STX:
    case CC1101_SFSTXON:
      return Cc1101Access::RejectedTxStrobe;
    case CC1101_SFTX:
      return Cc1101Access::RejectedTxFlush;
    default:
      return Cc1101Access::RejectedNotWhitelisted;
  }
}

constexpr bool cc1101_rx_allowed(uint8_t header) {
  return cc1101_classify(header) == Cc1101Access::Allowed;
}

constexpr bool cc1101_test_value_allowed(uint8_t addr, uint8_t val) {
  switch (addr) {
    case CC1101_REG_TEST2: return val == 0x81 || val == 0x88;
    case CC1101_REG_TEST1: return val == 0x35;
    case CC1101_REG_TEST0: return val == 0x09 || val == 0x0B;
    default: return false;  // FSTEST / PTEST / AGCTEST: never written
  }
}

// Value policy for a single configuration/test register write.
constexpr Cc1101Access cc1101_check_reg_value(uint8_t addr, uint8_t val) {
  if (addr == CC1101_REG_MCSM1) {
    const uint8_t rxoff = static_cast<uint8_t>((val >> 2) & 0x03);
    const uint8_t txoff = static_cast<uint8_t>(val & 0x03);
    if (rxoff == 0x01 || rxoff == 0x02 || txoff == 0x01 || txoff == 0x02) {
      return Cc1101Access::RejectedTxTransition;
    }
    return Cc1101Access::Allowed;
  }
  if (addr == CC1101_REG_PKTCTRL0) {
    return ((val >> 4) & 0x03) == 0x02 ? Cc1101Access::RejectedTxFormat : Cc1101Access::Allowed;
  }
  if (addr == CC1101_REG_FREND0) return Cc1101Access::RejectedPaConfig;
  if (addr >= CC1101_REG_FSTEST && addr <= CC1101_REG_TEST0) {
    return cc1101_test_value_allowed(addr, val) ? Cc1101Access::Allowed
                                                : Cc1101Access::RejectedTestRegister;
  }
  return Cc1101Access::Allowed;
}

// Full transfer check. data/data_len describe the bytes AFTER the header byte.
//   strobe: data_len == 0
//   single register write: data_len == 1
//   reads: data bytes are dummy clocks, ignored
constexpr Cc1101Access cc1101_check_transfer(uint8_t header, const uint8_t* data,
                                             size_t data_len) {
  const Cc1101Access h = cc1101_classify(header);
  if (h != Cc1101Access::Allowed) return h;
  const uint8_t addr = static_cast<uint8_t>(header & 0x3F);
  const bool read = (header & 0x80) != 0;
  if (read) return Cc1101Access::Allowed;
  if (addr >= 0x30) return data_len == 0 ? Cc1101Access::Allowed : Cc1101Access::RejectedMalformed;
  // single configuration/test register write
  if (data_len != 1 || data == nullptr) return Cc1101Access::RejectedMalformed;
  return cc1101_check_reg_value(addr, data[0]);
}

// ---------------------------------------------------------------- runtime gate
// Every SPI transfer in cc1101_driver goes through Cc1101LockGate::authorize().
// A refused transfer increments lock_violation_count and raises a pending flag so
// the main loop can emit a high-urgency rx_lock_violation event.
struct Cc1101LockGate {
  uint32_t lock_violation_count = 0;
  uint32_t pending_violations = 0;  // violations not yet reported as events
  uint8_t last_header = 0;
  Cc1101Access last_reason = Cc1101Access::Allowed;

  // Returns true if the transfer may go to the bus.
  bool authorize(uint8_t header, const uint8_t* data, size_t data_len) {
    const Cc1101Access a = cc1101_check_transfer(header, data, data_len);
    if (a == Cc1101Access::Allowed) return true;
    if (lock_violation_count != 0xFFFFFFFFu) ++lock_violation_count;
    if (pending_violations != 0xFFFFFFFFu) ++pending_violations;
    last_header = header;
    last_reason = a;
    return false;
  }
  // Returns and clears the pending count.
  uint32_t take_pending() {
    const uint32_t p = pending_violations;
    pending_violations = 0;
    return p;
  }
};

// Compile-time proof of the receive-only policy.
static_assert(cc1101_rx_allowed(CC1101_SRX), "SRX must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SIDLE), "SIDLE must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SFRX), "SFRX must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SCAL), "SCAL must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SRES), "SRES must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SNOP), "SNOP must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SXOFF), "SXOFF must be allowed");
static_assert(cc1101_rx_allowed(CC1101_SPWD), "SPWD must be allowed");
static_assert(cc1101_rx_allowed(CC1101_RXFIFO_BURST_READ), "RX FIFO read must be allowed");
static_assert(!cc1101_rx_allowed(CC1101_STX), "STX must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_SFSTXON), "SFSTXON must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_TXFIFO_SINGLE_WRITE), "TX FIFO write must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_TXFIFO_BURST_WRITE), "TX FIFO burst must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_SFTX), "SFTX must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_SWOR), "SWOR must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_SWORRST), "SWORRST must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_PATABLE), "PATABLE write must be rejected");
static_assert(!cc1101_rx_allowed(CC1101_PATABLE | CC1101_WRITE_BURST), "PATABLE burst write rejected");
static_assert(cc1101_rx_allowed(CC1101_PATABLE | CC1101_READ_SINGLE), "PATABLE read allowed");
// 0xF5 = burst read of status register 0x35 (MARCSTATE): allowed, it is a read.
static_assert(cc1101_rx_allowed(CC1101_STX | CC1101_READ_BURST), "MARCSTATE read must be allowed");
static_assert(cc1101_classify(CC1101_STX) == Cc1101Access::RejectedTxStrobe, "STX class");
static_assert(cc1101_classify(CC1101_TXFIFO_BURST_WRITE) == Cc1101Access::RejectedTxFifo,
              "TX FIFO class");
static_assert(!cc1101_rx_allowed(0x4D), "config burst writes must be rejected");
static_assert(!cc1101_rx_allowed(0x57), "MCSM1 burst write must be rejected");

// Values the driver actually writes must pass the value policy.
static_assert(cc1101_check_reg_value(CC1101_REG_MCSM1, 0x0F) == Cc1101Access::Allowed, "MCSM1 0x0F");
static_assert(cc1101_check_reg_value(CC1101_REG_PKTCTRL0, 0x32) == Cc1101Access::Allowed, "PKTCTRL0");
static_assert(cc1101_check_reg_value(CC1101_REG_IOCFG0, 0x0D) == Cc1101Access::Allowed, "IOCFG0");
static_assert(cc1101_check_reg_value(CC1101_REG_IOCFG2, 0x2E) == Cc1101Access::Allowed, "IOCFG2");
static_assert(cc1101_check_reg_value(CC1101_REG_TEST2, 0x81) == Cc1101Access::Allowed, "TEST2");
static_assert(cc1101_check_reg_value(CC1101_REG_TEST1, 0x35) == Cc1101Access::Allowed, "TEST1");
static_assert(cc1101_check_reg_value(CC1101_REG_TEST0, 0x09) == Cc1101Access::Allowed, "TEST0");
static_assert(cc1101_check_reg_value(0x12, 0x30) == Cc1101Access::Allowed, "MDMCFG2 0x30");

}  // namespace krestel
