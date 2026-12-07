#!/bin/sh
# Deploy the ARMv6 build to the Pi kiosk and restart only the game unit.
# Run after the release build per docs/armv6-build.md. The bridge and
# Xorg units are untouched.
set -eu

HOST=${1:-$MORSE_PI_HOST}
USER=${2:-moonug}
BIN=target/arm-unknown-linux-gnueabihf/release/morse-pi1
DEST=/home/moonug/morse-pi1/morse-pi1
SSH="ssh -o BatchMode=yes"

[ -x "$BIN" ] || {
    echo "$BIN missing - build first per docs/armv6-build.md" >&2
    exit 1
}

# --partial: the wifi link drops mid-copy often; resume instead of
# restarting. Land on a temp name and mv so the running unit never
# sees a partial binary.
rsync --partial -e "$SSH" "$BIN" "$USER@$HOST:$DEST.tmp"
$SSH "$USER@$HOST" \
    "chmod +x $DEST.tmp && mv $DEST.tmp $DEST && \
     sudo systemctl restart morse-game.service && \
     systemctl is-active morse-game.service"
echo "deployed $BIN to $USER@$HOST:$DEST, morse-game.service restarted"
