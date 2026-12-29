#!/data/data/com.termux/files/usr/bin/sh
# Builds ttyusb-proot next to this script
set -e
D=$(cd "$(dirname "$0")" && pwd)
pkg install -y git clang make python libtalloc proot termux-api

rm -rf "$D/proot-src"
git clone --depth 1 https://github.com/termux/proot "$D/proot-src"
sh "$D/patch.sh" "$D/proot-src" "$PREFIX/tmp"
cd "$D/proot-src/src"
CPPFLAGS="-DARG_MAX=131072" make proot
cp proot "$D/ttyusb-proot"
echo "Built $D/ttyusb-proot"
