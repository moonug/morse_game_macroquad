#!/bin/sh
exec zig cc -target arm-linux-gnueabihf -mcpu=arm1176jzf_s "$@"
