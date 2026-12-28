#!/bin/sh
# Extract and syntax-check both init-script variants emitted by install-krestel.sh.
set -eu

INSTALLER="${1:-scripts/orbic/install-krestel.sh}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT HUP INT TERM

awk '
  /cat > \/etc\/init.d\/kresteld <<PROCD_EOF/ { in_block=1; next }
  /^PROCD_EOF$/ { in_block=0 }
  in_block { print }
' "$INSTALLER" > "$TMP_DIR/kresteld-procd"

awk '
  /cat > \/etc\/init.d\/kresteld <<INITEOF/ { in_block=1; next }
  /^INITEOF$/ { in_block=0 }
  in_block { print }
' "$INSTALLER" > "$TMP_DIR/kresteld-sysv"

[ -s "$TMP_DIR/kresteld-procd" ] || { echo "procd init script block not found" >&2; exit 1; }
[ -s "$TMP_DIR/kresteld-sysv" ] || { echo "SysV init script block not found" >&2; exit 1; }

sh -n "$TMP_DIR/kresteld-procd"
sh -n "$TMP_DIR/kresteld-sysv"

grep -Fq 'procd_set_param command "$DAEMON" live' "$TMP_DIR/kresteld-procd"
grep -Fq 'start-stop-daemon --start' "$TMP_DIR/kresteld-sysv"

echo "generated procd and SysV init scripts: syntax and launch commands valid"
