#!/bin/sh
set -eu
umask 077
dbus-daemon --session --address="$DBUS_SESSION_BUS_ADDRESS" --fork --nopidfile
exec operit2 gateway run --no-listen
