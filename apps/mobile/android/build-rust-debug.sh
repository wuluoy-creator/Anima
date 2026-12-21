#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd)
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME to the Android SDK directory}}
toolchain="$sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64"
llvm="$toolchain/bin"
output="$root/apps/mobile/build/rust-jni"
export CARGO_TARGET_DIR="$root/core/target"
export RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384'

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$llvm/aarch64-linux-android31-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$llvm/llvm-ar"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$llvm/x86_64-linux-android31-clang"
export CC_x86_64_linux_android="$CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER"
export AR_x86_64_linux_android="$llvm/llvm-ar"

export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--target=aarch64-linux-android31 --sysroot=\"$toolchain/sysroot\""
export BINDGEN_EXTRA_CLANG_ARGS_x86_64_linux_android="--target=x86_64-linux-android31 --sysroot=\"$toolchain/sysroot\""

cd "$root/core"
cargo build --locked --package anima-bridge --target aarch64-linux-android --target x86_64-linux-android
install -D -m 0644 "$CARGO_TARGET_DIR/aarch64-linux-android/debug/libanima_bridge.so" "$output/arm64-v8a/libanima_bridge.so"
install -D -m 0644 "$CARGO_TARGET_DIR/x86_64-linux-android/debug/libanima_bridge.so" "$output/x86_64/libanima_bridge.so"
