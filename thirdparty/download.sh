#! /usr/bin/env bash
# Fetches the C libraries the UI core links against. Only FreeType and
# HarfBuzz are needed: the document backends were removed with the reader,
# and neither library needs zlib or libpng for what we use them for.

set -e

cd "$(dirname "$0")"

FREETYPE_VERSION=2.14.1
HARFBUZZ_VERSION=12.3.0

if [ ! -d freetype2 ] ; then
	echo "Downloading FreeType ${FREETYPE_VERSION}."
	mkdir freetype2
	wget -q -O freetype.tgz \
		"https://download.savannah.gnu.org/releases/freetype/freetype-${FREETYPE_VERSION}.tar.gz"
	tar -xz --strip-components 1 -C freetype2 -f freetype.tgz
	rm freetype.tgz
fi

if [ ! -d harfbuzz ] ; then
	echo "Downloading HarfBuzz ${HARFBUZZ_VERSION}."
	git clone --depth 1 --branch "$HARFBUZZ_VERSION" \
		https://github.com/harfbuzz/harfbuzz.git harfbuzz
	rm -rf harfbuzz/.git
fi
