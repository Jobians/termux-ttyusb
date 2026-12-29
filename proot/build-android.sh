#!/bin/sh
# Cross-compiles the bridge, PRoot and its loader for arm64 Android apps.
# Needs ANDROID_NDK_ROOT, git, make, curl, python3 and
# cargo with the aarch64-linux-android target.
set -e
D=$(cd "$(dirname "$0")" && pwd)
NDK=${ANDROID_NDK_ROOT:?set ANDROID_NDK_ROOT}
BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
CC=$BIN/aarch64-linux-android26-clang
W=$D/android-build
OUT=$D/../android/ttyusb/src/main/jniLibs/arm64-v8a
TALLOC=talloc-2.4.2

rm -rf "$W"
mkdir -p "$W/lib" "$OUT"

# talloc's own build system does not cross-compile easily: build its one file
curl -fsSL "https://www.samba.org/ftp/talloc/$TALLOC.tar.gz" | tar xz -C "$W"
cat > "$W/lib/replace.h" <<'H'
#include <errno.h>
#include <limits.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#define HAVE_VA_COPY 1
#define TALLOC_BUILD_VERSION_MAJOR 2
#define TALLOC_BUILD_VERSION_MINOR 4
#define TALLOC_BUILD_VERSION_RELEASE 2
#define _PUBLIC_ __attribute__((visibility("default")))
#ifndef MIN
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#endif
#define discard_const_p(type, ptr) ((type *)(intptr_t)(ptr))
H
cp "$W/$TALLOC/talloc.h" "$W/lib/"
"$CC" -O2 -fPIC -I"$W/lib" -c "$W/$TALLOC/talloc.c" -o "$W/lib/talloc.o"
"$BIN/llvm-ar" rcs "$W/lib/libtalloc.a" "$W/lib/talloc.o"

git clone --depth 1 https://github.com/termux/proot "$W/proot-src"
PYTHON=python3 sh "$D/patch.sh" "$W/proot-src" /tmp

# Exported, so that the makefile can still append its own flags
export CPPFLAGS="-DARG_MAX=131072 -I$W/lib"
export LDFLAGS="-L$W/lib -Wl,-z,max-page-size=16384"
make -C "$W/proot-src/src" proot CC="$CC" LD="$CC" STRIP="$BIN/llvm-strip" \
    OBJCOPY="$BIN/llvm-objcopy" OBJDUMP="$BIN/llvm-objdump"

# Android only runs programs that were installed as native libraries
cp "$W/proot-src/src/proot" "$OUT/libproot.so"
cp "$W/proot-src/src/loader/loader" "$OUT/libproot-loader.so"
"$BIN/llvm-strip" "$OUT/libproot.so" "$OUT/libproot-loader.so"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC" cargo build --release \
    --manifest-path "$D/../android/jni/Cargo.toml" --target aarch64-linux-android \
    --target-dir "$W/cargo"
cp "$W/cargo/aarch64-linux-android/release/libttyusb_jni.so" "$OUT/"
echo "Built $OUT"
