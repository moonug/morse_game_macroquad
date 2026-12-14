#!/bin/sh
# Deploy the ARMv6 build to the Pi kiosk and restart both units.
# Run after the release build per docs/armv6-build.md. Produces the
# whole deploy target: the persistent binary AND hardware/key_bridge.py
# in ~/morse-pi1. The Xorg unit is untouched.
set -eu

HOST=${1:-${MORSE_PI_HOST:?set MORSE_PI_HOST to the kiosk address}}
USER=${2:-${MORSE_PI_USER:-$(id -un)}}
BIN=target/arm-unknown-linux-gnueabihf/release/morse-pi1
BRIDGE=hardware/key_bridge.py
DIR=/home/moonug/morse-pi1
DEST=$DIR/morse-pi1
SSH="ssh -o BatchMode=yes"

[ -x "$BIN" ] || {
    echo "$BIN missing - build first per docs/armv6-build.md" >&2
    exit 1
}
case "$(file -b "$BIN")" in
    *ARM*|*arm*|*aarch64*) ;;
    *) echo "$BIN is not an ARM binary ($(file -b "$BIN"))" >&2; exit 1 ;;
esac

rollback() {
    echo "deploy failed: $1 - restoring previous binary/bridge" >&2
    $SSH "$USER@$HOST" \
        "cp $DEST.prev $DEST && cp $DIR/key_bridge.py.prev $DIR/key_bridge.py && \
         sudo systemctl restart morse-game.service morse-bridge.service" || true
    exit 1
}

$SSH "$USER@$HOST" "mkdir -p $DIR"
before=$($SSH "$USER@$HOST" "systemctl show morse-game.service -p MainPID --value")
# Stash the live files for rollback, and drop stale .tmp files so a
# --partial resume cannot append to a prefix from a different build.
$SSH "$USER@$HOST" \
    "rm -f $DEST.tmp $DIR/key_bridge.py.tmp; \
     [ -f $DEST ] && cp $DEST $DEST.prev || true; \
     [ -f $DIR/key_bridge.py ] && cp $DIR/key_bridge.py $DIR/key_bridge.py.prev || true"

# --partial: the wifi link drops mid-copy often; resume instead of
# restarting. Land on temp names and mv so a running unit never sees
# a partial file.
rsync --partial -e "$SSH" "$BIN" "$USER@$HOST:$DEST.tmp"
rsync --partial -e "$SSH" "$BRIDGE" "$USER@$HOST:$DIR/key_bridge.py.tmp"
$SSH "$USER@$HOST" \
    "chmod +x $DEST.tmp && mv $DEST.tmp $DEST && \
     mv $DIR/key_bridge.py.tmp $DIR/key_bridge.py && \
     sudo systemctl restart morse-game.service morse-bridge.service"

# The unit legitimately sits in 'activating' for minutes after a
# restart (the boot probes) - poll for active instead of one shot.
deadline=$(($(date +%s) + 120))
while true; do
    # is-active exits nonzero while activating/failed — under set -e a
    # bare assignment would kill the poll on the first iteration.
    state=$($SSH "$USER@$HOST" "systemctl is-active morse-game.service") || true
    [ "$state" = "active" ] && break
    [ "$(date +%s)" -lt "$deadline" ] || \
        rollback "morse-game.service did not reach active within 120s (last: $state)"
    sleep 5
done

after=$($SSH "$USER@$HOST" "systemctl show morse-game.service -p MainPID --value")
if [ -z "$after" ] || [ "$after" = "0" ] || [ "$after" = "$before" ]; then
    rollback "deploy did not take effect: MainPID before=$before after=$after"
fi
bridge_state=$($SSH "$USER@$HOST" "systemctl is-active morse-bridge.service") || true
[ "$bridge_state" = "active" ] || rollback "morse-bridge.service is '$bridge_state' after deploy"

echo "deployed $BIN + key_bridge.py to $USER@$HOST:$DIR, morse-game.service and morse-bridge.service restarted (game MainPID $before -> $after)"
