#!/usr/bin/env python3
"""Standalone XWD -> PNG converter for manual Pi framebuffer debugging.

Thin wrapper over the guarded decoder in e2e_crt_pi.py (header checks,
bytes-per-line and colormap handling); the earlier unguarded duplicate
here silently produced wrong PNGs on any non-Pi xwd layout.
"""
import gzip
import sys

from e2e_crt_pi import xwd_to_png


def convert(src, dst):
    with open(src, "rb") as fh:
        data = fh.read()
    if src.endswith(".gz"):
        data = gzip.decompress(data)
    xwd_to_png(data, dst)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(f"usage: {sys.argv[0]} <frame.xwd[.gz]> <out.png>")
    convert(sys.argv[1], sys.argv[2])
