# Packs PNG files into a Windows .ico of 32-bit DIB images, which Windows 95 reads (it does not read PNG-compressed icons). Standard library only.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: python3 -I ico.py OUT.ico a.png [b.png ...]        (8-bit RGBA, non-interlaced PNGs, as rsvg-convert writes them)
import struct
import sys
import zlib


def read_png(path):
	data = open(path, "rb").read()
	assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
	pos, idat, width, height = 8, b"", 0, 0
	while pos < len(data):
		length, kind = struct.unpack(">I4s", data[pos : pos + 8])
		body = data[pos + 8 : pos + 8 + length]
		pos += 12 + length
		if kind == b"IHDR":
			width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
			assert (depth, colour, interlace) == (8, 6, 0), "need 8-bit RGBA without interlace"
		elif kind == b"IDAT":
			idat += body
	raw = zlib.decompress(idat)
	stride = width * 4
	rows, prev = [], bytearray(stride)
	for y in range(height):
		start = y * (stride + 1)
		filt, line = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
		for i in range(stride):
			left = line[i - 4] if i >= 4 else 0
			up = prev[i]
			upleft = prev[i - 4] if i >= 4 else 0
			if filt == 1:
				line[i] = (line[i] + left) & 255
			elif filt == 2:
				line[i] = (line[i] + up) & 255
			elif filt == 3:
				line[i] = (line[i] + (left + up) // 2) & 255
			elif filt == 4:
				p = left + up - upleft
				pa, pb, pc = abs(p - left), abs(p - up), abs(p - upleft)
				pred = left if pa <= pb and pa <= pc else (up if pb <= pc else upleft)
				line[i] = (line[i] + pred) & 255
		rows.append(line)
		prev = line
	return width, height, rows


def dib(width, height, rows):
	# BITMAPINFOHEADER (height doubled for the AND mask), bottom-up BGRA pixels, then a 1-bit AND mask (all zero: the alpha channel does the work).
	header = struct.pack("<IiiHHIIiiII", 40, width, height * 2, 1, 32, 0, 0, 0, 0, 0, 0)
	pixels = b"".join(bytes(b for x in range(width) for b in (row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3])) for row in reversed(rows))
	mask_stride = ((width + 31) // 32) * 4
	return header + pixels + bytes(mask_stride * height)


images = [read_png(p) for p in sys.argv[2:]]
blobs = [dib(*image) for image in images]
out = struct.pack("<HHH", 0, 1, len(images))
offset = 6 + 16 * len(images)
for (width, height, _), blob in zip(images, blobs):
	out += struct.pack("<BBBBHHII", width % 256, height % 256, 0, 0, 1, 32, len(blob), offset)
	offset += len(blob)
open(sys.argv[1], "wb").write(out + b"".join(blobs))
