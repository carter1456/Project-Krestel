#!/usr/bin/env bash
# Project Krestel — ARMv7 build helper for the Orbic Speed RC400L.
#
#   scripts/orbic/build-armv7.sh            # report toolchains, build if possible
#   scripts/orbic/build-armv7.sh --check    # report only
#
# Target SoC: Qualcomm MDM9207, ARMv7, Linux 3.18.x. A fully static musl
# build can run on a compatible glibc or musl userspace because it carries its
# own C runtime; CPU ABI and kernel compatibility still require device testing.
# Dynamic builds must match the device libc and SQLite runtime.
# SQLite linking defaults to the versioned runtime library libsqlite3.so.0.
# For a bundled archive, set KRESTELD_SQLITE_LINK_KIND=static,
# KRESTELD_SQLITE_LIB=sqlite3, and KRESTELD_SQLITE_LIB_DIR=/path/to/armv7/lib.

set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
crate="$(cd "$here/../../daemon/kresteld" && pwd)"
check_only=0
[ "${1:-}" = "--check" ] && check_only=1

echo "Project Krestel ARMv7 build check"
echo "host: $(uname -m), $(rustc --version 2>/dev/null || echo 'rustc missing')"

sysroot="$(rustc --print sysroot 2>/dev/null || true)"
installed=""
if command -v rustup >/dev/null 2>&1; then
  installed="$(rustup target list --installed 2>/dev/null | tr '\n' ' ')"
  echo "rustup: present"
else
  echo "rustup: missing (distro rustc; extra targets need rustup or a target package)"
fi
if [ -n "$sysroot" ] && [ -d "$sysroot/lib/rustlib" ]; then
  installed="$installed $(ls "$sysroot/lib/rustlib" 2>/dev/null | grep -E '^(arm|thumb).*linux' | tr '\n' ' ')"
fi
installed="$(echo "$installed" | xargs 2>/dev/null || true)"
echo "installed Rust targets: ${installed:-none}"

for t in armv7-unknown-linux-musleabihf-gcc arm-linux-musleabihf-gcc arm-linux-gnueabihf-musl-gcc armv7l-linux-musleabihf-gcc armv7-unknown-linux-gnueabihf-gcc arm-linux-gnueabihf-gcc musl-gcc; do
  if command -v "$t" >/dev/null 2>&1; then echo "linker $t: present"; else echo "linker $t: missing"; fi
done

target=""
linker=""
if echo " $installed " | grep -q ' armv7-unknown-linux-musleabihf '; then
  # A musl Rust target must never be paired with a glibc cross-linker. That
  # mismatch can produce misleading link failures or the wrong runtime ABI.
  for t in armv7-unknown-linux-musleabihf-gcc arm-linux-musleabihf-gcc arm-linux-gnueabihf-musl-gcc armv7l-linux-musleabihf-gcc; do
    command -v "$t" >/dev/null 2>&1 && { linker="$t"; break; }
  done
  [ -n "$linker" ] && target="armv7-unknown-linux-musleabihf"
fi
if [ -z "$target" ] && echo " $installed " | grep -q ' armv7-unknown-linux-gnueabihf '; then
  for t in armv7-unknown-linux-gnueabihf-gcc arm-linux-gnueabihf-gcc; do
    if command -v "$t" >/dev/null 2>&1; then
      target="armv7-unknown-linux-gnueabihf"
      linker="$t"
      break
    fi
  done
fi

if [ -z "$target" ]; then
  cat <<'EOF'

RESULT: cannot cross-compile for ARMv7 on this machine yet.
Missing: an ARMv7 Rust standard library target and/or an ARMv7 C linker.

To prepare a build machine:
  # Install rustup and an ARMv7 hard-float target/toolchain.
  # For a self-contained build, prefer the musl target and a static SQLite archive:
  rustup target add armv7-unknown-linux-musleabihf
  # Install an ARMv7 musl cross-toolchain (for example, armv7-unknown-linux-musleabihf-gcc).
  # For dynamic linking instead, match the exact libc and SQLite ABI reported by the device:
  #   glibc: gcc-arm-linux-gnueabihf + armv7-unknown-linux-gnueabihf
  #   musl:  matching ARMv7 musl cross-toolchain + armv7-unknown-linux-musleabihf

Then re-run this script. The RC400L kernel is 3.18.x. A static musl build
avoids dependence on the device's libc and SQLite shared-library versions,
but still needs the correct ARMv7 hard-float ABI and supported kernel syscalls.
For a dynamic build, use a matching ARMv7 libsqlite3.so.0 or development library. The daemon supports KRESTELD_SQLITE_LINK_KIND=dylib|static, KRESTELD_SQLITE_LIB,
and KRESTELD_SQLITE_LIB_DIR. The default is the versioned dynamic library
libsqlite3.so.0.
EOF
  exit 3
fi

SQLITE_LINK_KIND="${KRESTELD_SQLITE_LINK_KIND:-dylib}"
SQLITE_LIB="${KRESTELD_SQLITE_LIB:-libsqlite3.so.0}"
SQLITE_LIB_DIR="${KRESTELD_SQLITE_LIB_DIR:-}"
if [ -n "$SQLITE_LIB_DIR" ]; then
  if [ ! -d "$SQLITE_LIB_DIR" ]; then
    echo "ERROR: KRESTELD_SQLITE_LIB_DIR does not exist: $SQLITE_LIB_DIR" >&2
    exit 4
  fi
  SQLITE_LIB_DIR="$(cd "$SQLITE_LIB_DIR" && pwd)"
  export KRESTELD_SQLITE_LIB_DIR="$SQLITE_LIB_DIR"
fi
case "$SQLITE_LINK_KIND" in
  static)
    [ "$SQLITE_LIB" = "libsqlite3.so.0" ] && SQLITE_LIB="sqlite3"
    SQLITE_FILE="lib${SQLITE_LIB}.a"
    ;;
  dylib)
    if [ "$SQLITE_LIB" = "sqlite3" ]; then
      SQLITE_FILE="libsqlite3.so"
    else
      SQLITE_FILE="$SQLITE_LIB"
    fi
    ;;
  *)
    echo "ERROR: KRESTELD_SQLITE_LINK_KIND must be dylib or static." >&2
    exit 4
    ;;
esac

if [ -n "$SQLITE_LIB_DIR" ]; then
  SQLITE_PATH="$SQLITE_LIB_DIR/$SQLITE_FILE"
else
  SQLITE_PATH="$("$linker" -print-file-name="$SQLITE_FILE")"
fi
if [ ! -f "$SQLITE_PATH" ]; then
  echo "ERROR: matching ARMv7 SQLite library not found: $SQLITE_FILE" >&2
  echo "Set KRESTELD_SQLITE_LIB_DIR to the target library directory or install it in the cross sysroot." >&2
  exit 4
fi

export KRESTELD_SQLITE_LINK_KIND="$SQLITE_LINK_KIND"
export KRESTELD_SQLITE_LIB="$SQLITE_LIB"
case "$target" in
  armv7-unknown-linux-musleabihf)
    export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER="$linker"
    ;;
  armv7-unknown-linux-gnueabihf)
    export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER="$linker"
    ;;
esac

echo "selected target: $target (linker $linker)"
echo "SQLite link mode: $SQLITE_LINK_KIND ($SQLITE_PATH)"
[ "$check_only" = "1" ] && exit 0
cd "$crate" || exit 1
var="CARGO_TARGET_$(echo "$target" | tr 'a-z-' 'A-Z_')_LINKER"
export "$var=$linker"
cargo build --release --target "$target" || exit 1
out="$crate/target/$target/release/kresteld"
echo "built: $out"
file "$out" 2>/dev/null || true
