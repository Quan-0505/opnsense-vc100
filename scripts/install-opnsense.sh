#!/bin/sh
# Install or upgrade os-vc100 plugin + vc100-opn-ui on OPNsense 26.x (FreeBSD 15.x)
# Usage: sh scripts/install-opnsense.sh /path/to/ac [/path/to/vc100-opn-ui]
set -eu

AC_BIN="${1:-}"
UI_BIN="${2:-}"
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_DIR="$(dirname -- "$SCRIPT_DIR")"

if [ ! -f "$AC_BIN" ]; then
    echo "Usage: $0 /path/to/ac [/path/to/vc100-opn-ui]" >&2
    exit 1
fi

echo "[1/5] Loading FreeBSD linux64 kernel module..."
kldload linux64 2>/dev/null || true

echo "[2/5] Installing OPNsense MVC plugin files..."
cp -R "$REPO_DIR/os-vc100/boot" /
cp -R "$REPO_DIR/os-vc100/usr" /
chmod 755 /usr/local/etc/rc.d/vc100

echo "[3/5] Installing static binaries with Linux ELF branding..."
mkdir -p /usr/local/libexec/vc100
install -m 755 "$AC_BIN" /usr/local/libexec/vc100/ac.new
brandelf -t Linux /usr/local/libexec/vc100/ac.new
mv /usr/local/libexec/vc100/ac.new /usr/local/libexec/vc100/ac

if [ -n "$UI_BIN" ] && [ -f "$UI_BIN" ]; then
    install -m 755 "$UI_BIN" /usr/local/libexec/vc100/vc100-opn-ui.new
    brandelf -t Linux /usr/local/libexec/vc100/vc100-opn-ui.new
    mv /usr/local/libexec/vc100/vc100-opn-ui.new /usr/local/libexec/vc100/vc100-opn-ui
fi

echo "[4/5] Reloading OPNsense configd & template registry..."
service configd restart
configctl template reload OPNsense/VC100 || true
/usr/local/etc/rc.configure_plugins || true

echo "[5/5] Done. Open OPNsense WebGUI -> Services -> VC100 -> Settings & Console."
