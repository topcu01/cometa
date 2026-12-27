# Cometa for Android

The same flight core as on the computer (`crates/core`) behind one screen: live video, battery, height, distance, two sticks, Safe mode and a large button to land. The app is in Turkish for now.

**State (2.3.0):** tried in the Android 15 emulator against a simulated Neo. Not yet with a real phone or a real drone. The code that pairs over Bluetooth and joins the Wi-Fi compiles, but has never met either.

## Build

Needs Rust, a JDK 21, the Android SDK (platform 36, build tools) and the NDK. No Gradle.

```sh
rustup target add aarch64-linux-android
ANDROID_SDK=… ANDROID_NDK=… JAVA_HOME=… android/build.sh
```

It leaves `target/android-app/cometa-debug.apk`. With `KEYSTORE` and `KEYSTORE_PASS` it is signed for release. Android 12 or later.

A debug build flies a simulated drone if it is started with its address: `adb shell am start -n io.github.topcu01.cometa/.MainActivity --es ip 10.0.2.2 --ei port 9003`.

## Which drone

The first pairing needs the button of the drone. From then on the app remembers its Bluetooth address, joins only that radio (BSSID), and looks for no other. With several Neos in range and none known, it refuses.

## When something fails

| What | What the app does |
|---|---|
| The link is lost | Nothing reaches the drone, not even centred sticks: the last thing it heard may be a stick held to one side. The core asks again by itself. If the silence passed 8 s, it lands the drone when the link returns; left stick up cancels |
| Low battery | At 12 % the core starts a landing, in Safe mode too |
| The app breaks | It centres the sticks before closing. If Android kills it outright, the last stick sent stands |
| A call | It rings as a notification: the pilot keeps the sticks, also after answering |
| Another app in front | Sticks centred within 250 ms, the link stays; they answer again once released |

What the drone does by itself when it hears nothing has not been tested.

## What the Neo does alone when the signal is lost

Not known. On the ground and in Safe mode the button **Bağlantı kopunca ne yapar?** asks once (`0x03/0x3C`, "RC Lost Action Get" in the public dissectors) and shows the answer as raw bytes, or that none came within three seconds. There is no command in the app that changes it.

## The record of a flight

From the moment the motors run the app writes one line a second to `Android/data/io.github.topcu01.cometa/files/ucuslar/ucus-NNN.csv` on the phone: charge, current, voltage, metres from the take-off point, height, speed, satellites, sticks and the age of the telemetry. No coordinates, no serial number, and nothing leaves the phone by itself. The Neo telemetry that Cometa reads has no wind.
