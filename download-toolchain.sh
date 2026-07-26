#! /usr/bin/env bash
# Installs the ARM cross toolchain the device build needs, into toolchain/.
#
# This is koxtoolchain's kobov4 profile: gcc 14.2 against glibc 2.19. Building
# it from source works too but takes about 25 minutes, and on a host with
# gcc 15 it needs coaxing -- crosstool-ng's vendored configure scripts predate
# C23, which gcc 15 defaults to. The published release is the same toolchain,
# so fetch that instead.

set -e

cd "$(dirname "$0")"

VERSION=2025.05
SHA256=d0a3a450eebf6b67961f5b7302b71deac64db676ca45a6b8210854dceb7a8f7d
URL="https://github.com/koreader/koxtoolchain/releases/download/${VERSION}/kobov4.tar.gz"

TRIPLE=arm-kobov4-linux-gnueabihf

if [ -x "toolchain/x-tools/${TRIPLE}/bin/${TRIPLE}-gcc" ] ; then
	echo "The toolchain is already installed in toolchain/."
	exit 0
fi

mkdir -p toolchain

echo "Downloading kobov4 ${VERSION} (108 MB)."
wget -q --show-progress -O toolchain/kobov4.tar.gz "$URL"
echo "${SHA256}  toolchain/kobov4.tar.gz" | sha256sum -c -

# The tarball's paths already start with x-tools/, which is the layout
# gen-tc.sh installs, so the two paths are interchangeable from here on.
tar -xz -C toolchain -f toolchain/kobov4.tar.gz
rm toolchain/kobov4.tar.gz

echo "Installed toolchain/x-tools/${TRIPLE}."
