#!/bin/sh
# Cross-compiles the bridge, PRoot and its loader for arm64 Android apps.
# Needs ANDROID_NDK_ROOT, git, make, curl, python3,
# boltffi_cli 0.33.2 and cargo with the aarch64-linux-android target.
set -eu

SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)
. "$SCRIPT_DIR/common.sh"

NDK_DIR=${ANDROID_NDK_ROOT:?set ANDROID_NDK_ROOT}
TOOLCHAIN_DIR=$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64/bin
CC=$TOOLCHAIN_DIR/aarch64-linux-android26-clang
BUILD_DIR=$SCRIPT_DIR/android-build
JNI_LIBS_DIR=$SCRIPT_DIR/../android/ttyusb/src/main/jniLibs/arm64-v8a
TALLOC_RELEASE=talloc-2.4.2

# talloc's own build system does not cross-compile easily: build its one file
build_talloc() {
    curl -fsSL "https://www.samba.org/ftp/talloc/$TALLOC_RELEASE.tar.gz" | tar xz -C "$BUILD_DIR"
    cp "$SCRIPT_DIR/talloc/replace.h" "$BUILD_DIR/$TALLOC_RELEASE/talloc.h" "$BUILD_DIR/lib/"
    "$CC" -O2 -fPIC -I"$BUILD_DIR/lib" -c "$BUILD_DIR/$TALLOC_RELEASE/talloc.c" -o "$BUILD_DIR/lib/talloc.o"
    "$TOOLCHAIN_DIR/llvm-ar" rcs "$BUILD_DIR/lib/libtalloc.a" "$BUILD_DIR/lib/talloc.o"
}

build_proot() {
    fetch_proot "$BUILD_DIR/proot-src" /tmp

    # Exported, so that the makefile can still append its own flags
    export CPPFLAGS="-DARG_MAX=131072 -I$BUILD_DIR/lib"
    export LDFLAGS="-L$BUILD_DIR/lib -Wl,-z,max-page-size=16384"
    make -C "$BUILD_DIR/proot-src/src" proot CC="$CC" LD="$CC" STRIP="$TOOLCHAIN_DIR/llvm-strip" \
        OBJCOPY="$TOOLCHAIN_DIR/llvm-objcopy" OBJDUMP="$TOOLCHAIN_DIR/llvm-objdump"

    # Android only runs programs that were installed as native libraries
    cp "$BUILD_DIR/proot-src/src/proot" "$JNI_LIBS_DIR/libproot.so"
    cp "$BUILD_DIR/proot-src/src/loader/loader" "$JNI_LIBS_DIR/libproot-loader.so"
    "$TOOLCHAIN_DIR/llvm-strip" "$JNI_LIBS_DIR/libproot.so" "$JNI_LIBS_DIR/libproot-loader.so"
}

# Builds the Rust library and generates its Kotlin bindings into dist/android
build_bridge() {
    (cd "$SCRIPT_DIR/.." && ANDROID_NDK_HOME="$NDK_DIR" CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC" \
        boltffi pack android --release)
}

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/lib" "$JNI_LIBS_DIR"
build_talloc
build_proot
build_bridge
echo "Built $JNI_LIBS_DIR and $SCRIPT_DIR/../dist/android"
