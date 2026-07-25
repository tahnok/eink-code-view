#! /usr/bin/env bash
# Builds the on-device package: unzip it into .adds/ on the Kobo.

set -e
cd "$(dirname "$0")"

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
cp -P libs/libfreetype.so.6* libs/libharfbuzz.so.0* "$STAGE/libs/"
cp -R fonts icons keyboard-layouts "$STAGE/"
cp dist/codeview.sh "$STAGE/"
cp dist/repos-sample.toml "$STAGE/"
cp LICENSE-AGPLv3 "$STAGE/"

# Shrink the payload: the device has limited space and no debugger.
arm-linux-gnueabihf-strip "$STAGE/codeview" "$STAGE"/libs/*.so.*

cd build
# -y stores symlinks as symlinks, instead of duplicating their targets.
zip -qry ../codeview.zip codeview
cd ..

echo "Wrote codeview.zip ($(du -h codeview.zip | cut -f1))."
echo "Unzip it into .adds/ on the Kobo, so the app lands in .adds/codeview/."
