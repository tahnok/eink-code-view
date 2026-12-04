#! /bin/sh
# Launcher for the Kobo. Started by KFMon or NickelMenu, which run it as
# root with Nickel still up; we stop Nickel first and bring it back after.

WORKDIR=$(dirname "$0")
cd "$WORKDIR" || exit 1
HERE=$(pwd)

# Inherit Wi-Fi and locale settings from Nickel before stopping it. The
# entries in /proc/<pid>/environ are separated by NUL rather than newline, so
# they have to be split apart before grep can anchor a match on each one. The
# loop reads from a file instead of a pipe, because the subshell a pipe would
# create takes the exports down with it.
NICKEL_PID=$(pidof -s nickel)
NICKEL_ENV=/tmp/codeview-nickel.env
if [ -n "$NICKEL_PID" ] ; then
	tr '\0' '\n' < /proc/"$NICKEL_PID"/environ \
		| grep -aE '^(INTERFACE|WIFI_MODULE|DBUS_SESSION_BUS_ADDRESS|NICKEL_HOME|LANG)=' \
		> "$NICKEL_ENV"
	while read -r entry ; do
		# shellcheck disable=SC2163 # each line is already a NAME=value pair
		export "$entry"
	done < "$NICKEL_ENV"
	rm -f "$NICKEL_ENV"
fi

sync
killall -TERM nickel hindenburg sickel fickel adobehost foxitpdf iink \
	dhcpcd-dbus dhcpcd fmon > /dev/null 2>&1

# The device model drives framebuffer and touch handling.
KOBO_TAG=/mnt/onboard/.kobo/version
if [ -e "$KOBO_TAG" ] ; then
	MODEL_NUMBER=$(cut -f 6 -d ',' "$KOBO_TAG" | sed -e 's/^[0-]*//')
	export MODEL_NUMBER
fi

# Keep the log from growing without bound across sessions.
[ -e info.log ] && [ "$(stat -c '%s' info.log)" -gt $((1<<18)) ] && mv info.log archive.log

# Our libraries stay scoped to our own process: Nickel links its own freetype
# and harfbuzz, and picking these up instead stops it from starting.
LD_LIBRARY_PATH="$HERE/libs" LIBC_FATAL_STDERR_=1 ./codeview >> info.log 2>&1

# Hand the device back to Nickel. The boot animation — the cycling dots —
# loops until something kills it, so it has to go to the background or the
# relaunch below is never reached.
/etc/init.d/on-animator.sh > /dev/null 2>&1 &

if [ -x ./nickel.sh ] ; then
	./nickel.sh > "$HERE/nickel.log" 2>&1 &
else
	# Nickel needs its own libraries, and a working directory that isn't the
	# one this package was unzipped into.
	cd / || exit 1
	export LD_LIBRARY_PATH=/usr/local/Kobo
	( /usr/local/Kobo/pickel disable.rtc.alarm
	  /usr/local/Kobo/nickel -platform kobo -skipFontLoad ) > "$HERE/nickel.log" 2>&1 &
fi
