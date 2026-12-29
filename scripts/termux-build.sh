#!/data/data/com.termux/files/usr/bin/bash
# Builds the Termux binaries inside termux-docker.
# The repository is mounted at /in (read-only), results go to /out.
set -e

BUILD_DIR=$HOME/build
mkdir "$BUILD_DIR"
cp -r /in/Cargo.* /in/src /in/proot "$BUILD_DIR/"
cd "$BUILD_DIR"

sh proot/build.sh
dpkg-query -W -f='${Version}' libtalloc > /out/talloc.version

pkg install -y rust
cargo build --release

cp target/release/ttyusb proot/ttyusb-proot /out/
tar czf /out/source.tar.gz --exclude=.git --exclude='*.o' \
    --exclude=ttyusb-proot Cargo.* src proot
cp Cargo.lock /out/
chmod 644 /out/*
