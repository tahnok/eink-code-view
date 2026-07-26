#! /usr/bin/env bash
# Puts the Kobo cross toolchain on PATH. Source this, don't run it:
#
#     source ./toolchain-env.sh
#
# package.sh and thirdparty/build.sh source it themselves, so this is only
# needed to drive cargo against the device target by hand.
#
# The host's gcc-arm-linux-gnueabihf won't do. It links against whatever glibc
# the distribution ships, and the Kobo's userland is far older: the binary
# comes back with unresolvable GLIBC_2.25-and-later version symbols and the
# loader refuses to start it. koxtoolchain's kobov4 profile targets glibc 2.19
# and cortex-a9, which is old enough for the device and new enough for Rust's
# standard library (it needs getauxval, so 2.16 at the earliest).

KOBO_TRIPLE=arm-kobov4-linux-gnueabihf
KOBO_TOOLCHAIN=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/toolchain/x-tools/${KOBO_TRIPLE}

if [ ! -x "${KOBO_TOOLCHAIN}/bin/${KOBO_TRIPLE}-gcc" ] ; then
	echo "The Kobo cross toolchain is missing. Run ./download-toolchain.sh." 1>&2
	return 1 2>/dev/null || exit 1
fi

# Sourcing this twice shouldn't grow PATH without bound.
case ":${PATH}:" in
	*":${KOBO_TOOLCHAIN}/bin:"*) ;;
	*) PATH="${KOBO_TOOLCHAIN}/bin:${PATH}" ;;
esac

export KOBO_TRIPLE PATH
