#!/usr/bin/env bash
set -euo pipefail

if (( $# < 3 )); then
  echo "Usage: bash $0 <chromium-executable> <browser-profile-directory> <gateway-command> [arguments...]" >&2
  exit 2
fi

if (( EUID == 0 )); then
  echo "Run the Moss browser session as the non-root gateway service user." >&2
  exit 2
fi

# Chromium inherits this session when a browser operation starts it.
export OPERIT_BROWSER_PATH="$1"
export OPERIT_BROWSER_PROFILE="$2"
shift 2
if [[ ! -x "$OPERIT_BROWSER_PATH" || "$OPERIT_BROWSER_PROFILE" != /* || "$OPERIT_BROWSER_PROFILE" == / ]]; then
  echo "Specify an executable browser and an absolute dedicated profile directory." >&2
  exit 2
fi
mkdir -p -m 700 -- "$OPERIT_BROWSER_PROFILE"
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
exec xvfb-run -a -s '-screen 0 1280x800x24 +extension COMPOSITE -nolisten tcp' \
  dbus-run-session -- bash -c '
    set -euo pipefail
    openbox &
    manager_pid=$!
    "$@" &
    gateway_pid=$!

    cleanup() {
      trap - EXIT
      kill -TERM "$gateway_pid" "$manager_pid" 2>/dev/null || true
      wait "$gateway_pid" "$manager_pid" 2>/dev/null || true
    }
    trap cleanup EXIT
    trap "exit 143" TERM
    trap "exit 130" INT
    wait "$gateway_pid"
  ' moss-browser-session "$@"
