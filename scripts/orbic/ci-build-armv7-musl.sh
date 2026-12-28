#!/usr/bin/env bash
# Build a static ARMv7 musl candidate for the RC400L in the pinned rust-musl-cross image.
# The exact RC400L libc/ABI must still be confirmed by probe-rc400l.sh on hardware.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SQLITE_VERSION="3550000"
SQLITE_URL="https://www.sqlite.org/2026/sqlite-amalgamation-${SQLITE_VERSION}.zip"
SQLITE_SHA3="d1ae05ff834bde94ce8d795034d3727ea12fae09711b96703539ba580b824214"
IMAGE="messense/rust-musl-cross@sha256:dd494898259cf6981f9832bfd4437ddfc8393605164b3c242e4efe8a6bc30dfb"
TMP="${RUNNER_TEMP:-/tmp}/krestel-armv7-musl"
ZIP="$TMP/sqlite-amalgamation.zip"
SQLITE_DIR="$TMP/sqlite"

mkdir -p "$SQLITE_DIR"
curl -fsSL "$SQLITE_URL" -o "$ZIP"
actual_sha="$(openssl dgst -sha3-256 "$ZIP" | awk '{print $NF}')"
if [ "$actual_sha" != "$SQLITE_SHA3" ]; then
  echo "SQLite amalgamation SHA3-256 mismatch" >&2
  echo "expected: $SQLITE_SHA3" >&2
  echo "actual:   $actual_sha" >&2
  exit 1
fi
unzip -q "$ZIP" -d "$SQLITE_DIR"

# The image runs as an unprivileged rust user; grant that user write access to
# this ephemeral CI workspace so Cargo can create target/ and the static library.
chmod -R a+rwX "$ROOT" "$SQLITE_DIR"

docker run --rm \
  -v "$ROOT:/home/rust/src" \
  -v "$SQLITE_DIR:/tmp/krestel-sqlite:ro" \
  -w /home/rust/src \
  "$IMAGE" sh -ec '
    SQLITE_SRC=/tmp/krestel-sqlite/sqlite-amalgamation-3550000/sqlite3.c
    test -f "$SQLITE_SRC"
    mkdir -p /home/rust/src/.armv7-sqlite
    "$TARGET_CC" -march=armv7-a -mfpu=vfpv3-d16 -mfloat-abi=hard -O2 -fPIC \
      -DSQLITE_THREADSAFE=1 \
      -DSQLITE_OMIT_LOAD_EXTENSION \
      -DSQLITE_DEFAULT_MEMSTATUS=0 \
      -c "$SQLITE_SRC" -o /home/rust/src/.armv7-sqlite/sqlite3.o
    "$TARGET_AR" rcs /home/rust/src/.armv7-sqlite/libsqlite3.a /home/rust/src/.armv7-sqlite/sqlite3.o
    cd /home/rust/src/daemon/kresteld
    KRESTELD_SQLITE_LINK_KIND=static \
      KRESTELD_SQLITE_LIB=sqlite3 \
      KRESTELD_SQLITE_LIB_DIR=/home/rust/src/.armv7-sqlite \
      cargo build --release --target armv7-unknown-linux-musleabihf
    BIN=/home/rust/src/daemon/kresteld/target/armv7-unknown-linux-musleabihf/release/kresteld
    test -x "$BIN"
    file "$BIN"
    readelf -h "$BIN" | grep -q "Machine:.*ARM"
  '

echo "ARMv7 musl candidate built: daemon/kresteld/target/armv7-unknown-linux-musleabihf/release/kresteld"
