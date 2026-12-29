#!/data/data/com.termux/files/usr/bin/sh
# Builds ttyusb-proot next to this script
set -eu

SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)
. "$SCRIPT_DIR/common.sh"
PROOT_DIR=$SCRIPT_DIR/proot-src

pkg install -y git clang make python libtalloc proot termux-api

rm -rf "$PROOT_DIR"
fetch_proot "$PROOT_DIR" "$PREFIX/tmp"
CPPFLAGS="-DARG_MAX=131072" make -C "$PROOT_DIR/src" proot
cp "$PROOT_DIR/src/proot" "$SCRIPT_DIR/ttyusb-proot"

echo "Built $SCRIPT_DIR/ttyusb-proot"
