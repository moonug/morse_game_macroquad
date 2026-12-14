#!/bin/sh
# Package a built binary as target/dist/morse-pi1-<key>-<version>.tar.xz
# (+ .sha256). Version: $VERSION, else `git describe`, else short sha.
set -eu

key=${1:?usage: package-target.sh <pi1|pi2|pi345|rv64>}
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

case $key in
    pi1)   triple=arm-unknown-linux-gnueabihf ;;
    pi2)   triple=armv7-unknown-linux-gnueabihf ;;
    pi345) triple=aarch64-unknown-linux-gnu ;;
    rv64)  triple=riscv64gc-unknown-linux-gnu ;;
    *) echo "unknown target key: $key (pi1|pi2|pi345|rv64)" >&2; exit 2 ;;
esac

bin="target/$triple/release/morse-pi1"
[ -x "$bin" ] || { echo "$bin missing - build first (just build $key)" >&2; exit 1; }

version=${VERSION:-$(git describe --tags --always --dirty 2>/dev/null || git rev-parse --short HEAD)}
version=${version#v}
name="morse-pi1-$key-$version"
dist="$ROOT/target/dist"
mkdir -p "$dist"
# Drop stale packages (CI restores target/ from cache, dist included):
# artifact uploads glob target/dist/* and must see only this build.
rm -f "$dist"/morse-pi1-*.tar.xz "$dist"/morse-pi1-*.tar.xz.sha256
tar -cJf "$dist/$name.tar.xz" -C "$ROOT" "$bin"
if command -v sha256sum >/dev/null 2>&1; then
    (cd "$dist" && sha256sum "$name.tar.xz" > "$name.tar.xz.sha256")
else
    (cd "$dist" && shasum -a 256 "$name.tar.xz" > "$name.tar.xz.sha256")
fi
echo "packaged: target/dist/$name.tar.xz"
