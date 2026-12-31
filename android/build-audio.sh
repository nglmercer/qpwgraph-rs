#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_NDK_HOME="${ANDROID_HOME:?Set ANDROID_HOME}/ndk/28.2.13676358"
export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"
cargo ndk -t x86_64 -t arm64-v8a -t armeabi-v7a --platform 26 \
  -o android/app/src/main/jniLibs build --release --locked -p pw-graph-relay-android
