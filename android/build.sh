#!/usr/bin/env bash
# Builds the Android app with the tools of the SDK alone.
#   ANDROID_SDK, ANDROID_NDK, JAVA_HOME; OUT=<folder>; ABIS="arm64-v8a x86_64"
#   KEYSTORE=<file> KEYSTORE_PASS=<password> signs the release; without them it is a debug build.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/android-app}
ABIS=${ABIS:-arm64-v8a}
TOOLS=$(ls -d "$ANDROID_SDK"/build-tools/* | sort -V | tail -1)
PLATFORM=$ANDROID_SDK/platforms/android-36/android.jar
BIN=$ANDROID_NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
export PATH=$JAVA_HOME/bin:$PATH
mkdir -p "$OUT"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/classes" "$WORK/apk/lib"

for abi in $ABIS; do
    case $abi in
        arm64-v8a) triple=aarch64-linux-android ;;
        x86_64) triple=x86_64-linux-android ;;
        *) echo "unknown ABI: $abi" >&2; exit 1 ;;
    esac
    under=${triple//-/_}
    export "CC_$under=$BIN/${triple}31-clang" "CXX_$under=$BIN/${triple}31-clang++" "AR_$under=$BIN/llvm-ar"
    export "CARGO_TARGET_${under^^}_LINKER=$BIN/${triple}31-clang"
    cargo build --release --locked -p cometa-android --target "$triple"
    mkdir -p "$WORK/apk/lib/$abi"
    "$BIN/llvm-strip" -o "$WORK/apk/lib/$abi/libcometa_android.so" \
        "${CARGO_TARGET_DIR:-target}/$triple/release/libcometa_android.so"
done

VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
IFS=. read -r major minor patch <<< "$VERSION"
DEBUG=(--debug-mode)
[ -n "${KEYSTORE:-}" ] && DEBUG=()
"$TOOLS/aapt2" compile --dir android/res -o "$WORK/res.zip"
"$TOOLS/aapt2" link -o "$WORK/base.apk" -I "$PLATFORM" --manifest android/AndroidManifest.xml \
    --min-sdk-version 31 --target-sdk-version 36 --version-name "$VERSION" \
    --version-code $((major * 10000 + minor * 100 + patch)) "${DEBUG[@]}" "$WORK/res.zip"
find android/src -name '*.java' > "$WORK/sources"
javac -nowarn -Xlint:-options -source 17 -target 17 -classpath "$PLATFORM" -d "$WORK/classes" @"$WORK/sources"
find "$WORK/classes" -name '*.class' > "$WORK/compiled"
"$TOOLS/d8" --release --min-api 31 --lib "$PLATFORM" --output "$WORK/apk" @"$WORK/compiled"
cp "$WORK/base.apk" "$WORK/app.apk"
(cd "$WORK/apk" && jar --update --file ../app.apk --no-manifest classes.dex && jar --update --file ../app.apk --no-manifest --no-compress lib)
"$TOOLS/zipalign" -P 16 -f 4 "$WORK/app.apk" "$WORK/aligned.apk"
if [ -z "${KEYSTORE:-}" ]; then
    KEYSTORE=$OUT/debug.keystore KEYSTORE_PASS=android
    [ -f "$KEYSTORE" ] || keytool -genkeypair -keystore "$KEYSTORE" -storepass android -alias cometa \
        -keyalg RSA -keysize 2048 -validity 10000 -dname CN=Debug 2> /dev/null
    NAME=cometa-debug.apk
else
    NAME=cometa-$VERSION.apk
fi
export KEYSTORE_PASS
"$TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass env:KEYSTORE_PASS --out "$OUT/$NAME" "$WORK/aligned.apk"
ls -l "$OUT/$NAME"
