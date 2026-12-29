#!/bin/sh
# Collects the AAR and its source into release/
set -eu

VERSION=$(sh "$(dirname "$0")/version.sh")

mkdir release
cp android/ttyusb/build/outputs/aar/ttyusb-release.aar "release/ttyusb-$VERSION.aar"

# The exact patched PRoot and talloc that went into the AAR
rm -f proot/android-build/proot-src/src/proot proot/android-build/proot-src/src/loader/loader
tar czf "release/ttyusb-android-$VERSION-source.tar.gz" \
    --exclude=.git --exclude='*.o' --exclude='*.a' \
    --exclude=android/ttyusb/src/main/jniLibs --exclude=android/.gradle \
    --exclude='android/*/build' \
    Cargo.* boltffi.toml LICENSE src proot android
