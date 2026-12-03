#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
: "${ANDROID_HOME:?Pon ANDROID_HOME a tu SDK de Android}"
: "${ANDROID_NDK_HOME:?Pon ANDROID_NDK_HOME al NDK r27d}"
: "${JAVA_HOME:?Pon JAVA_HOME a JDK 17 o 21}"
case "$(uname -s)" in
  Linux) host=linux-x86_64 ;;
  Darwin) host=darwin-x86_64 ;;
  *) echo "Usa Linux, WSL2 o macOS." >&2; exit 1 ;;
esac
toolchain="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-"$root/core/target"}"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$toolchain/aarch64-linux-android26-clang"
export CC_aarch64_linux_android="$toolchain/aarch64-linux-android26-clang"
export AR_aarch64_linux_android="$toolchain/llvm-ar"
test -x "$CC_aarch64_linux_android"
cargo build --manifest-path "$root/core/Cargo.toml" --locked --release --target aarch64-linux-android
dir="$root/android/app/src/main/jniLibs/arm64-v8a"
mkdir -p "$dir"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/release/libtv_optimizer_core.so" "$dir/"
"${GRADLE_BIN:-gradle}" -p "$root/android" :app:assembleDebug
echo "$root/android/app/build/outputs/apk/debug/app-debug.apk"
