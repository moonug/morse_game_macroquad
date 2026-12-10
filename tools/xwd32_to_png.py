import gzip, struct, sys, zlib


def convert(src, dst):
    d = gzip.open(src, "rb").read() if src.endswith(".gz") else open(src, "rb").read()
    h = struct.unpack(">25I", d[:100])
    hsz, w, hh = h[0], h[4], h[5]
    assert h[11] == 24 or h[11] == 32, h[11]
    # The Pi's xwd (header says 24bpp) actually dumps 4 bytes/pixel.
    px = d[hsz:hsz + 4 * w * hh]
    print(dst, w, hh, "data", len(d) - hsz)
    raw = bytearray()
    for y in range(hh):
        row = px[y * 4 * w:(y + 1) * 4 * w]
        raw.append(0)
        for x in range(w):
            b, g, r, _ = row[x * 4:x * 4 + 4]
            raw += bytes((r, g, b))
    def chunk(tag, data):
        c = tag + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c))
    png = (b"\x89PNG\r\n\x1a\n"
           + chunk(b"IHDR", struct.pack(">IIBBBBB", w, hh, 8, 2, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
           + chunk(b"IEND", b""))
    open(dst, "wb").write(png)


convert(sys.argv[1], sys.argv[2])
