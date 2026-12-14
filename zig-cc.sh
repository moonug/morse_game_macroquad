#!/bin/sh
# Zig cc linker driver for cross builds (tools/build-target.sh sets
# ZIG_CC_TARGET/ZIG_CC_CPU per board; unset keeps the Pi 1B defaults).
target=${ZIG_CC_TARGET-arm-linux-gnueabihf}
cpu=${ZIG_CC_CPU-arm1176jzf_s}
if [ -n "$cpu" ]; then
    exec zig cc -target "$target" -mcpu="$cpu" "$@"
fi
exec zig cc -target "$target" "$@"
