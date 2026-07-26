#! /usr/bin/env bash
# Cross-compiles FreeType and HarfBuzz for the Kobo, into ../libs.
#
# FreeType is built without zlib, libpng, and brotli: those are only needed
# for compressed and color-bitmap font formats, which this app doesn't use.
# HarfBuzz is built without glib, ICU, and Cairo for the same reason.

set -e

cd "$(dirname "$0")"

source ../toolchain-env.sh

TRIPLE=$KOBO_TRIPLE
export CFLAGS="-O2 -mcpu=cortex-a9 -mfpu=neon"
export CXXFLAGS="$CFLAGS"

echo "Building FreeType."
(cd freetype2 && ./configure --host=${TRIPLE} \
	--with-zlib=no --with-png=no --with-bzip2=no \
	--with-harfbuzz=no --with-brotli=no \
	--disable-static --enable-shared >/dev/null && make -s -j"$(nproc)")

# HarfBuzz needs FreeType: core calls hb_ft_font_create to shape with the
# same face it rasterizes with. Point pkg-config at the FreeType we just
# cross-compiled rather than the host's.
echo "Building HarfBuzz."
FT_DIR=$(pwd)/freetype2
mkdir -p pkgconfig
sed -e "s|^prefix=.*|prefix=${FT_DIR}|" \
    -e "s|^exec_prefix=.*|exec_prefix=${FT_DIR}|" \
    -e "s|^libdir=.*|libdir=${FT_DIR}/objs/.libs|" \
    -e "s|^includedir=.*|includedir=${FT_DIR}/include|" \
    -e "s|-L/usr/local/lib|-L${FT_DIR}/objs/.libs|" \
    -e "s|^Cflags:.*|Cflags: -I${FT_DIR}/include|" \
    freetype2/builds/unix/freetype2.pc > pkgconfig/freetype2.pc

(cd harfbuzz && rm -rf build && PKG_CONFIG_LIBDIR="$(dirname "$(pwd)")/pkgconfig" \
	meson setup \
	-Dglib=disabled -Dicu=disabled -Dcairo=disabled -Dfreetype=enabled \
	-Dtests=disabled -Ddocs=disabled -Dutilities=disabled \
	-Ddefault_library=shared \
	--cross-file ../kobo-meson.txt --buildtype release build >/dev/null \
	&& meson compile -C build >/dev/null)

mkdir -p ../libs
cp -P freetype2/objs/.libs/libfreetype.so* ../libs/
cp -P harfbuzz/build/src/libharfbuzz.so ../libs/
# The glob also matches Meson's private artifact directory, libharfbuzz.so.<ver>.p.
for lib in harfbuzz/build/src/libharfbuzz.so.[0-9]* ; do
	[ -d "$lib" ] || cp -P "$lib" ../libs/
done
echo "Done. Libraries are in libs/."
