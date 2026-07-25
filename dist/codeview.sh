#! /bin/sh
# Launcher for the Kobo. Started by KFMon or NickelMenu, which run it as
# root with Nickel still up; we stop Nickel first and bring it back after.

WORKDIR=$(dirname "$0")
cd "$WORKDIR" || exit 1

# Inherit Wi-Fi and locale settings from Nickel before stopping it.
# shellcheck disable=SC2046
export $(grep -sE '^(INTERFACE|WIFI_MODULE|DBUS_SESSION_BUS_ADDRESS|NICKEL_HOME|LANG)=' \
	/proc/"$(pidof -s nickel)"/environ)

sync
killall -TERM nickel hindenburg sickel fickel adobehost foxitpdf iink \
	dhcpcd-dbus dhcpcd fmon > /dev/null 2>&1

# The device model drives framebuffer and touch handling.
KOBO_TAG=/mnt/onboard/.kobo/version
if [ -e "$KOBO_TAG" ] ; then
	MODEL_NUMBER=$(cut -f 6 -d ',' "$KOBO_TAG" | sed -e 's/^[0-]*//')
	export MODEL_NUMBER
fi

export LD_LIBRARY_PATH="libs:${LD_LIBRARY_PATH}"

# Keep the log from growing without bound across sessions.
[ -e info.log ] && [ "$(stat -c '%s' info.log)" -gt $((1<<18)) ] && mv info.log archive.log

LIBC_FATAL_STDERR_=1 ./codeview >> info.log 2>&1

# Hand the device back to Nickel.
if [ -x ./nickel.sh ] ; then
	./nickel.sh &
else
	/etc/init.d/on-animator.sh > /dev/null 2>&1
	( /usr/local/Kobo/pickel disable.rtc.alarm
	  /usr/local/Kobo/nickel -platform kobo -skipFontLoad ) &
fi
