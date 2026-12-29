#!/bin/sh
# Packs the output of termux-build.sh (out/) into release/
set -eu

VERSION=$(sh "$(dirname "$0")/version.sh")
USR_DIR=pkg/data/data/com.termux/files/usr
LIB_DIR=$USR_DIR/lib/termux-ttyusb

mkdir -p "$USR_DIR/bin" "$LIB_DIR" pkg/DEBIAN release
install -m 755 out/ttyusb out/ttyusb-proot "$LIB_DIR/"
ln -s ../lib/termux-ttyusb/ttyusb "$USR_DIR/bin/ttyusb"

cat > pkg/DEBIAN/control <<CONTROL
Package: termux-ttyusb
Version: $VERSION
Architecture: aarch64
Maintainer: $GITHUB_REPOSITORY_OWNER
Depends: libtalloc (>= $(cat out/talloc.version)), termux-api
Description: Use a CH340, CP210x, FT232R or CDC-ACM USB serial device as /dev/ttyUSB0
CONTROL

dpkg-deb --root-owner-group -Zxz --build pkg "release/termux-ttyusb_${VERSION}_aarch64.deb"
cp out/source.tar.gz release/
