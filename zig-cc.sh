#!/bin/sh
# Zig cc linker driver for cross builds (tools/build-target.sh sets
# ZIG_CC_TARGET/ZIG_CC_CPU per board; unset keeps the Pi 1B defaults).
target=${ZIG_CC_TARGET-arm-linux-gnueabihf}
cpu=${ZIG_CC_CPU-arm1176jzf_s}
# Newer rustc passes GNU ld's --fix-cortex-a53-* errata flags for
# aarch64-unknown-linux-gnu; zig cc rejects them. Drop them (the
# workarounds only matter for Pi 3 A53 silicon errata).
n=$#
i=0
while [ $i -lt $n ]; do
    a=$1
    shift
    case $a in
        --fix-cortex-a53-*|-Wl,--fix-cortex-a53-*) ;;
        *) set -- "$@" "$a" ;;
    esac
    i=$((i + 1))
done
if [ -n "$cpu" ]; then
    exec zig cc -target "$target" -mcpu="$cpu" "$@"
fi
exec zig cc -target "$target" "$@"
