#if defined(ARDUINO)
#include "cc1101_driver.h"

#include "krestel/cc1101_rx_guard.h"

namespace krestel {

namespace {

// Configuration registers
constexpr uint8_t IOCFG2 = 0x00, IOCFG0 = 0x02, FIFOTHR = 0x03, PKTCTRL0 = 0x08;
constexpr uint8_t FSCTRL1 = 0x0B, FSCTRL0 = 0x0C, FREQ2 = 0x0D, FREQ1 = 0x0E, FREQ0 = 0x0F;
constexpr uint8_t MDMCFG4 = 0x10, MDMCFG3 = 0x11, MDMCFG2 = 0x12, MDMCFG1 = 0x13, MDMCFG0 = 0x14;
constexpr uint8_t MCSM1 = 0x17, MCSM0 = 0x18, FOCCFG = 0x19, AGCCTRL2 = 0x1B, AGCCTRL1 = 0x1C;
constexpr uint8_t AGCCTRL0 = 0x1D, FREND1 = 0x21, FSCAL3 = 0x23, FSCAL2 = 0x24, FSCAL1 = 0x25;
constexpr uint8_t FSCAL0 = 0x26, TEST2 = 0x2C, TEST1 = 0x2D, TEST0 = 0x2E;
constexpr uint8_t PARTNUM = 0x30, VERSION = 0x31, RSSI = 0x34, MARCSTATE = 0x35;

// BENCH-VERIFY: frequency words assume a 26.000 MHz crystal (standard CC1101
// modules). FREQ = f_hz * 2^16 / 26e6.
constexpr uint32_t kFreqWord[kSubGhzBandCount] = {0x0C1D8A, 0x10B071, 0x216276, 0x23313B};

// BENCH-VERIFY: RSSI offset is 74 dB per TI DN505 for most data rates.
constexpr int kRssiOffsetDb = 74;

// BENCH-VERIFY: band-dependent front-end calibration (FSCTRL1 / TEST2 / TEST1 /
// FREND1) — typical SmartRF values; confirm sensitivity on your module.
struct BandCal {
  uint8_t fsctrl1, test2, test1, frend1;
};
constexpr BandCal kBandCal[kSubGhzBandCount] = {
    {0x06, 0x81, 0x35, 0x56},  // 315
    {0x06, 0x81, 0x35, 0x56},  // 433.92
    {0x08, 0x81, 0x35, 0x56},  // 868
    {0x08, 0x81, 0x35, 0x56},  // 915
};

// GDO0 edge ring (ISR producer, loop consumer)
constexpr size_t kEdgeCap = 128;
volatile uint32_t g_edge_time[kEdgeCap];
volatile uint16_t g_edge_head = 0;
volatile uint16_t g_edge_tail = 0;
volatile uint32_t g_edges_dropped = 0;
int g_gdo0_pin = -1;

void IRAM_ATTR gdo0_isr() {
  const uint16_t next = static_cast<uint16_t>((g_edge_head + 1) % kEdgeCap);
  if (next == g_edge_tail) {
    ++g_edges_dropped;
    return;
  }
  g_edge_time[g_edge_head] = micros();
  g_edge_head = next;
}

}  // namespace

// The ONLY function in this driver that touches the SPI bus. The gate decides
// before chip-select is asserted; a refused transfer never reaches the CC1101.
bool Cc1101Rx::spi_guarded(uint8_t header, const uint8_t* tx, size_t tx_len, uint8_t* rx) {
  if (!gate_.authorize(header, tx, tx_len)) return false;
  spi_.beginTransaction(SPISettings(4000000, MSBFIRST, SPI_MODE0));
  select();
  spi_.transfer(header);
  for (size_t i = 0; i < tx_len; ++i) {
    const uint8_t in = spi_.transfer(tx != nullptr ? tx[i] : 0);
    if (rx != nullptr) rx[i] = in;
  }
  deselect();
  spi_.endTransaction();
  return true;
}

bool Cc1101Rx::strobe(uint8_t s) { return spi_guarded(s, nullptr, 0, nullptr); }

bool Cc1101Rx::write_reg(uint8_t addr, uint8_t val) {
  return spi_guarded(addr, &val, 1, nullptr);
}

uint8_t Cc1101Rx::read_reg(uint8_t addr) {
  uint8_t v = 0;
  spi_guarded(static_cast<uint8_t>(addr | CC1101_READ_SINGLE), nullptr, 1, &v);
  return v;
}

uint8_t Cc1101Rx::read_status(uint8_t addr) {
  uint8_t v = 0;
  spi_guarded(static_cast<uint8_t>(addr | CC1101_READ_BURST), nullptr, 1, &v);
  return v;
}

bool Cc1101Rx::begin() {
  pinMode(pins_.csn, OUTPUT);
  deselect();
  spi_.begin(pins_.sck, pins_.miso, pins_.mosi, -1);

  // Manual reset sequence (TI CC1101 datasheet section 19.1)
  deselect();
  delayMicroseconds(5);
  select();
  delayMicroseconds(10);
  deselect();
  delayMicroseconds(45);
  strobe(CC1101_SRES);
  delay(1);

  const uint8_t pn = read_status(PARTNUM);
  const uint8_t ver = read_status(VERSION);
  // CC1101 PARTNUM is 0x00; VERSION must be a real, non-bus-sentinel
  // revision value. Merely seeing two different floating-bus bytes is not
  // sufficient evidence that a CC1101 answered the probe.
  present_ = pn == 0x00 && ver != 0x00 && ver != 0xFF;
  if (!present_) {
    // Do not configure or tune an absent device. Floating MISO can otherwise
    // make later RSSI reads look like real RF activity.
    return false;
  }

  strobe(CC1101_SIDLE);

  // Asynchronous serial mode, infinite packet length: demodulated data on GDO0.
  write_reg(IOCFG2, 0x2E);   // Hi-Z
  write_reg(IOCFG0, 0x0D);   // serial data output
  write_reg(FIFOTHR, 0x47);
  write_reg(PKTCTRL0, 0x32); // async serial mode, no whitening/CRC
  write_reg(FSCTRL0, 0x00);
  // BENCH-VERIFY: OOK, ~4.8 kBaud, ~200 kHz RX bandwidth (MDMCFG4/3/2).
  write_reg(MDMCFG4, 0x87);
  write_reg(MDMCFG3, 0x93);
  write_reg(MDMCFG2, 0x30);   // OOK, no sync word (async)
  write_reg(MDMCFG1, 0x02);
  write_reg(MDMCFG0, 0xF8);
  write_reg(MCSM1, 0x0F);     // stay in RX after RX
  write_reg(MCSM0, 0x18);     // auto-calibrate IDLE -> RX
  write_reg(FOCCFG, 0x16);
  write_reg(AGCCTRL2, 0x07);
  write_reg(AGCCTRL1, 0x00);
  write_reg(AGCCTRL0, 0x91);
  write_reg(FSCAL3, 0xE9);
  write_reg(FSCAL2, 0x2A);
  write_reg(FSCAL1, 0x00);
  write_reg(FSCAL0, 0x1F);
  write_reg(TEST0, 0x09);

  g_gdo0_pin = pins_.gdo0;
  pinMode(pins_.gdo0, INPUT);

  if (!tune(Band315)) {
    present_ = false;
    return false;
  }
  return true;
}

bool Cc1101Rx::tune(uint8_t band) {
  if (band >= kSubGhzBandCount) return false;
  strobe(CC1101_SIDLE);
  strobe(CC1101_SFRX);
  const uint32_t fw = kFreqWord[band];
  write_reg(FREQ2, static_cast<uint8_t>(fw >> 16));
  write_reg(FREQ1, static_cast<uint8_t>(fw >> 8));
  write_reg(FREQ0, static_cast<uint8_t>(fw));
  write_reg(FSCTRL1, kBandCal[band].fsctrl1);
  write_reg(TEST2, kBandCal[band].test2);
  write_reg(TEST1, kBandCal[band].test1);
  write_reg(FREND1, kBandCal[band].frend1);
  strobe(CC1101_SCAL);
  delayMicroseconds(800);  // calibration time (BENCH-VERIFY)
  return strobe(CC1101_SRX);
}

float Cc1101Rx::read_rssi_dbm() {
  const uint8_t raw = read_status(RSSI);
  const int v = raw >= 128 ? static_cast<int>(raw) - 256 : static_cast<int>(raw);
  return static_cast<float>(v) / 2.0f - static_cast<float>(kRssiOffsetDb);
}

uint8_t Cc1101Rx::marc_state() { return static_cast<uint8_t>(read_status(MARCSTATE) & 0x1F); }
uint8_t Cc1101Rx::part_num() { return read_status(PARTNUM); }
uint8_t Cc1101Rx::version() { return read_status(VERSION); }

void Cc1101Rx::enable_edge_capture(bool on) {
  if (g_gdo0_pin < 0) return;
  if (on) {
    attachInterrupt(digitalPinToInterrupt(g_gdo0_pin), gdo0_isr, CHANGE);
  } else {
    detachInterrupt(digitalPinToInterrupt(g_gdo0_pin));
  }
}

size_t Cc1101Rx::take_pulses(uint16_t* out, size_t cap) {
  size_t n = 0;
  noInterrupts();
  uint16_t tail = g_edge_tail;
  const uint16_t head = g_edge_head;
  interrupts();
  bool have_prev = false;
  uint32_t prev = 0;
  while (tail != head) {
    const uint32_t t = g_edge_time[tail];
    tail = static_cast<uint16_t>((tail + 1) % kEdgeCap);
    if (have_prev && n < cap) {
      const uint32_t d = t - prev;
      out[n++] = static_cast<uint16_t>(d > 65535u ? 65535u : d);
    }
    prev = t;
    have_prev = true;
  }
  noInterrupts();
  g_edge_tail = tail;
  interrupts();
  return n;
}

}  // namespace krestel
#endif  // ARDUINO
