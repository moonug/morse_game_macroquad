#!/bin/sh
# Cross-build morse-pi1 for one board target: pi1 | pi2 | pi345 | rv64.
# Sets up the Rust target, downloads/caches the arch ALSA sysroot,
# pins the CPU via RUSTFLAGS (env RUSTFLAGS overrides .cargo/config
# rustflags, so the CPU must travel here), links through zig-cc.sh.
# Multiple keys build sequentially. See docs/armv6-build.md.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
[ "$#" -ge 1 ] || { echo "usage: $0 <pi1|pi2|pi345|rv64> [...]" >&2; exit 2; }

if command -v rustup >/dev/null 2>&1; then
    export RUSTC="$(rustup which rustc)"
    CARGO="$(rustup which cargo)"
else
    CARGO=cargo
fi

# macOS hosts here have a broken `cc` shim on PATH (rejects -lSystem
# when linking host build scripts); route the host linker to Apple
# clang. No-op off Darwin.
if [ "$(uname -s)" = Darwin ] && [ -x /usr/bin/clang ]; then
    export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=${CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER:-/usr/bin/clang}
fi

build_one() {
    key=$1
    case $key in
        pi1)
            triple=arm-unknown-linux-gnueabihf; cpu=arm1176jzf-s
            zig_target=arm-linux-gnueabihf; zig_cpu=arm1176jzf_s
            deb_url=https://deb.debian.org/debian/pool/main/a/alsa-lib/libasound2_1.2.8-1+b1_armhf.deb
            libdir=arm-linux-gnueabihf ;;
        pi2)
            triple=armv7-unknown-linux-gnueabihf; cpu=cortex-a7
            zig_target=arm-linux-gnueabihf; zig_cpu=cortex_a7
            deb_url=https://deb.debian.org/debian/pool/main/a/alsa-lib/libasound2_1.2.8-1+b1_armhf.deb
            libdir=arm-linux-gnueabihf ;;
        pi345)
            triple=aarch64-unknown-linux-gnu; cpu=
            # .2.36: bookworm libasound references GLIBC_2.34 symbols
            # absent from zig's default aarch64 glibc stubs. Binaries
            # then require glibc >= 2.36 (Debian bookworm+).
            zig_target=aarch64-linux-gnu.2.36; zig_cpu=
            deb_url=https://deb.debian.org/debian/pool/main/a/alsa-lib/libasound2_1.2.8-1+b1_arm64.deb
            libdir=aarch64-linux-gnu ;;
        rv64)
            triple=riscv64gc-unknown-linux-gnu; cpu=
            # .2.38: trixie libasound references __isoc23_*@GLIBC_2.38.
            zig_target=riscv64-linux-gnu.2.38; zig_cpu=
            deb_url=https://deb.debian.org/debian/pool/main/a/alsa-lib/libasound2t64_1.2.14-1+deb13u1_riscv64.deb
            libdir=riscv64-linux-gnu ;;
        *) echo "unknown target key: $key (pi1|pi2|pi345|rv64)" >&2; exit 2 ;;
    esac

    if command -v rustup >/dev/null 2>&1; then
        rustup target list --installed | grep -qx "$triple" \
            || rustup target add "$triple"
    fi

    sysroot="${MORSE_SYSROOT_ROOT:-${TMPDIR:-/tmp}/morse-pi1-sysroots}/$key"
    mkdir -p "$sysroot"
    lib="$sysroot/usr/lib/$libdir"
    if [ ! -e "$lib/libasound.so" ]; then
        debfile="$sysroot/$(basename "$deb_url")"
        [ -f "$debfile" ] || curl -fL -o "$debfile" "$deb_url"
        (cd "$sysroot" && rm -rf usr && ar -x "$debfile" && tar -xf data.tar.xz)
        for so in "$lib"/libasound.so.2.*; do
            ln -sf "$(basename "$so")" "$lib/libasound.so.2"
            ln -sf "$(basename "$so")" "$lib/libasound.so"
            break
        done
    fi

    upper=$(printf %s "$triple" | tr '[:lower:]' '[:upper:]' | tr '-' '_')
    rustflags="-L native=$lib"
    [ -n "$cpu" ] && rustflags="-C target-cpu=$cpu $rustflags"
    echo "==> build $key ($triple, cpu=${cpu:-generic}, sysroot=$sysroot)"
    ZIG_CC_TARGET=$zig_target ZIG_CC_CPU=$zig_cpu \
    RUSTFLAGS="$rustflags" \
        env "CARGO_TARGET_${upper}_LINKER=./zig-cc.sh" \
        "$CARGO" build --release --target "$triple" --bin morse-pi1
    echo "built: target/$triple/release/morse-pi1"
}

for key in "$@"; do
    build_one "$key"
done
