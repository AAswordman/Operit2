#!/bin/sh
set -eu
umask 077
dbus-daemon --session --address="$DBUS_SESSION_BUS_ADDRESS" --fork --nopidfile
for route in ${OPERIT_EGRESS_ROUTES:-}; do
    address=${route%:*}
    port=${route##*:}
    socat "TCP4-LISTEN:$port,bind=$address,reuseaddr,fork,max-children=32" \
        "UNIX-CONNECT:/run/operit-egress/$address-$port.sock" &
done
exec operit2 gateway run --no-listen
