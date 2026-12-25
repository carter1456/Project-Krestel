# Rooting the Orbic RC400L

Device-specific rooting notes for the Verizon Orbic Speed (RC400L). These are starting points —
verify against your exact firmware build before flashing anything.

> Rooting can brick your device. Back up all partitions first. You accept the risk.

---

## Prerequisites

- ADB enabled on the Orbic (developer options → USB debugging)
- Host computer with `adb` and `fastboot`
- Micro-USB or USB-C cable
- Known-good backup of `mtdblock7` and any other partitions you plan to touch

---

## Step 1 — Check bootloader state

```bash
adb reboot bootloader
fastboot oem device-info
```

Look for `Device unlocked: true` or `unlocked: 1`. If locked, you'll need an unlock method
specific to your firmware build (this varies by carrier and firmware version).

---

## Step 2 — Back up partitions

```bash
adb shell "su -c 'dd if=/dev/block/mtdblock7 of=/sdcard/mtdblock7.bin'"
adb pull /sdcard/mtdblock7.bin ./backup/
```

Repeat for any partition you might modify. Store backups off-device.

---

## Step 3 — Gain root

Methods that have been reported on Qualcomm MDM9207-based hotspots:

- **ADB root:** `adb root` (only works on userdebug/eng builds)
- **Exploit-based:** Look for public exploits for your specific firmware version
- **Custom recovery:** Flash TWRP or similar if available for the RC400L
- **EDL mode:** Qualcomm Emergency Download Mode for unbricking / flashing unsigned images

> If none of these apply to your build, stop here. Do not attempt unverified exploits on a
> device you depend on.

---

## Step 4 — Verify root

```bash
adb shell "su -c id"
```

Should return `uid=0(root)`.

---

## Step 5 — Enable USB host/OTG

The Orbic's USB-C port normally acts as a device (peripheral). Krestel needs it to act as a
host so the internal USB hub and sensors can connect.

```bash
# Check current USB role
adb shell "cat /sys/class/usb_role/usb0/role"   # path varies by kernel

# Force host mode (may require writing to a sysfs node or using a GPIO toggle)
# Example — verify the exact path on your kernel:
adb shell "su -c 'echo host > /sys/class/usb_role/usb0/role'"
```

This setting may not persist across reboots. Add it to an init script or the `kresteld.init`
service startup.

---

## Step 6 — Verify /dev nodes

Check that the nodes Krestel needs exist:

```bash
adb shell "ls -l /dev/diag /dev/ttyACM0 /dev/fb0"
```

- `/dev/diag` — Qualcomm diagnostic interface (cellular)
- `/dev/ttyACM0` — ESP32-S3 serial (when connected)
- `/dev/fb0` — framebuffer for the 1.4" LCD

If any are missing, you may need kernel modules, device-tree changes, or different device paths.

---

## Partition map (typical MDM9207)

| Partition | Purpose |
|-----------|---------|
| mtdblock0 | Bootloader |
| mtdblock1 | Boot / kernel |
| mtdblock2 | Recovery |
| mtdblock3 | System |
| mtdblock4 | Vendor |
| mtdblock5 | Config / persistence |
| mtdblock6 | Radio / modem |
| mtdblock7 | aboot / boot config |

> Your partition numbers may differ. Check `/proc/partitions` or `cat /proc/mtd` before writing.
