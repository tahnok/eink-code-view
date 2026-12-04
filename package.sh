#! /usr/bin/env bash
# Builds the on-device package: unzip it into .adds/ on the Kobo.

set -e
cd "$(dirname "$0")"

source ./toolchain-env.sh

TARGET=arm-unknown-linux-gnueabihf
BIN=target/${TARGET}/release/codeview
STAGE=build/codeview

if [ ! -e libs/libfreetype.so.6 ] || [ ! -e libs/libharfbuzz.so.0 ] ; then
	echo "Cross-compiled libraries are missing." 1>&2
	echo "Run ./thirdparty/download.sh && ./thirdparty/build.sh first." 1>&2
	exit 1
fi

echo "Building ${BIN}."
cargo build --release --target "$TARGET" -p codeview-app

rm -rf build
mkdir -p "$STAGE/libs"

cp "$BIN" "$STAGE/"
# The .adds/ partition is FAT32, which can't store symlinks, so resolve them
# here: these names are the SONAMEs the binary records in DT_NEEDED.
cp -L libs/libfreetype.so.6 libs/libharfbuzz.so.0 "$STAGE/libs/"
cp -R fonts icons keyboard-layouts "$STAGE/"
cp dist/codeview.sh "$STAGE/"
cp dist/repos-sample.toml "$STAGE/"
cp LICENSE-AGPLv3 "$STAGE/"

# Shrink the payload: the device has limited space and no debugger.
"${KOBO_TRIPLE}-strip" "$STAGE/codeview" "$STAGE"/libs/*.so.*

cd build
zip -qr ../codeview.zip codeview
cd ..

echo "Wrote codeview.zip ($(du -h codeview.zip | cut -f1))."
echo "Unzip it into .adds/ on the Kobo, so the app lands in .adds/codeview/."
