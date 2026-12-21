#!/usr/bin/env bash
set -euo pipefail
exec > >(tee "$RUNNER_TEMP/anima-device.txt") 2>&1

apk="$RUNNER_TEMP/anima-debug/anima-debug.apk"
package=com.zying.anima.debug
activity="$package/com.zying.anima.MainActivity"

printf 'Commit: %s\n' "$GITHUB_SHA"
adb shell getprop ro.build.fingerprint
adb shell getprop ro.product.cpu.abi
page_size=$(adb shell getconf PAGE_SIZE | tr -d '\r')
printf 'Kernel page size: %s B\n' "$page_size"
test "$page_size" = "$ANIMA_EXPECTED_PAGE_SIZE"
adb shell cmd connectivity airplane-mode enable
adb install "$apk"
for trial in {1..10}; do
  adb shell am force-stop "$package"
  launch=$(adb shell am start -W -n "$activity" | tr -d '\r')
  grep -Fx 'Status: ok' <<< "$launch"
  duration=$(awk '/^TotalTime: [0-9]+$/ {print $2 " ms"; exit}' <<< "$launch")
  printf 'Cold activity launch %02d: %s\n' "$trial" "${duration:-timing unavailable}"
  adb shell pidof "$package"
done
adb uninstall "$package"

# Flutter reads the package ID before it builds the integration test APK.
apk_output=build/app/outputs/flutter-apk
mkdir -p "$apk_output"
cp "$apk" "$apk_output/app-debug.apk"

flutter test --no-pub integration_test/m1_offline_test.dart -d "$ANDROID_SERIAL"
flutter test --no-pub integration_test/m0_test.dart -d "$ANDROID_SERIAL" \
  --dart-define="ANIMA_EXPECTED_PAGE_SIZE=$ANIMA_EXPECTED_PAGE_SIZE"
