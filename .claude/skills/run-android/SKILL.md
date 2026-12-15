---
name: run-android
description: Build, install, launch, drive and screenshot the Resonate Android app on an emulator from the agent shell. Use whenever the Compose UI needs to be seen or exercised for real, after any change to android/app, or to give the emulator a demo music library.
---

# Running the Resonate Android app

The SDK is at `$HOME/Android/Sdk`; `adb` and `emulator` are not on the agent shell's PATH.

```bash
export ANDROID_HOME=$HOME/Android/Sdk
export PATH=$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH
adb devices
emulator -list-avds
```

If no device is listed, start the first AVD in the background (`emulator -avd <name> -no-snapshot-save &`)
and wait for `adb wait-for-device` and `adb shell getprop sys.boot_completed` to answer `1`.

## Build, install, launch

From the repository root (Gradle builds the Rust library and the Kotlin bindings first, only for
the device's ABI when it is named, which halves the Rust build):

```bash
android/gradlew -p android :app:installDebug -q -Presonate.debugAbis="$(adb shell getprop ro.product.cpu.abi | tr -d '\r')"
adb shell am force-stop org.resonate.android
adb shell am start -n org.resonate.android/.MainActivity
```

## See it

```bash
adb exec-out screencap -p > "$SCRATCH/shot.png"
```

Read the PNG. Coordinates for `adb shell input tap X Y` are in the device's pixels (1080×2400 on a
medium phone). Every key element carries a `testTag` exported as its resource id
(`testTagsAsResourceId`), so bounds come from the hierarchy:

```bash
adb shell uiautomator dump /sdcard/ui.xml >/dev/null && adb shell cat /sdcard/ui.xml
```

Check both themes and large text, then put them back:

```bash
adb shell cmd uimode night yes        # no to return
adb shell settings put system font_scale 2.0   # 1.0 to return
```

## A library to look at

An empty emulator shows the empty states. To give it songs, generate tagged files with covers on
the host (`ffmpeg` sine tones, `metaflac --import-picture-from`), push them under
`/sdcard/Download/<folder>/`, index them and grant access:

```bash
adb push "<album folder>" "/sdcard/Download/Resonate Demo/"
adb shell content call --method scan_volume --uri content://media --arg external_primary
adb shell pm grant org.resonate.android android.permission.READ_MEDIA_AUDIO
```

Then choose **Use Downloads** in the app (Library's menu or Settings → Music folders).

## December's Wrapped offer

The offer needs a counted listen in the current year and no `wrapped-reminded` year in
`library-features`. On a debug build, stop the app, pull `files/documents.sqlite` with
`adb exec-out run-as org.resonate.android cat`, insert rows into `listens`
(`track`, `began` in seconds, `heard_ms`, `counted` 1, `elsewhere` 0) with the host's `sqlite3`, push it
back through `/data/local/tmp` and `run-as … cp` (deleting its `-wal` and `-shm`), and drop the
`wrapped-reminded` line from `shared_prefs/library-features.xml` the same way (to set it to a year
instead, replace that line: a second line for the key is read as the later one). Launch: the snackbar stands about ten seconds
after five of quiet, and the year is kept as soon as it is shown, so poll the hierarchy for
*Open Wrapped* and tap in the same command.

## Several agents, one emulator

Installs replace each other's build. Hold a lock for each whole install-drive-screenshot sequence:
`flock "$SCRATCH/emulator.lock" bash -c '…'`.
