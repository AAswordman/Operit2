#!/bin/sh
# Installs a native relay binary and its systemd service without a container runtime.
set -eu

if [ "$(id -u)" -ne 0 ]; then
    printf '%s\n' 'Run this installer with sudo.' >&2
    exit 1
fi
if [ "$#" -ne 1 ]; then
    printf '%s\n' 'Usage: sudo sh tools/apps/external/relay/install.sh /path/to/operit-relay' >&2
    exit 1
fi
relay_binary=$1
relay_script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ ! -f "$relay_binary" ] || [ ! -x "$relay_binary" ]; then
    printf '%s\n' 'The relay binary must be an executable file for this server.' >&2
    exit 1
fi
command -v systemctl >/dev/null
command -v install >/dev/null
command -v od >/dev/null
test -f "$relay_script_dir/operit-relay.service"

install -m 0755 "$relay_binary" /usr/local/bin/operit-relay
install -m 0644 "$relay_script_dir/operit-relay.service" /etc/systemd/system/operit-relay.service
if [ ! -e /etc/operit-relay.env ]; then
    # Restrict access before generating and writing the private registration key.
    umask 077
    relay_token=$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')
    if [ "${#relay_token}" -ne 64 ]; then
        printf '%s\n' 'Could not generate the registration key.' >&2
        exit 1
    fi
    (
        set -C
        printf 'OPERIT_RELAY_BIND=0.0.0.0:37197\nOPERIT_RELAY_TOKEN=%s\n' "$relay_token" > /etc/operit-relay.env
    )
fi
chmod 0600 /etc/operit-relay.env
systemctl daemon-reload
systemctl enable operit-relay.service
systemctl restart operit-relay.service
systemctl --no-pager --full status operit-relay.service
printf '%s\n' \
    'Relay installed. Allow TCP and UDP 37197 in your firewall/security group.' \
    'Read the receiver registration key: sudo cat /etc/operit-relay.env' \
    'View logs: journalctl -u operit-relay -f'
