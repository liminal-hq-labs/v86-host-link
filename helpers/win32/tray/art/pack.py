# Packs 16 by 16 PNGs (what `rsvg-convert` writes) into 16-colour .ico files on one fixed palette, and can draw them enlarged for review. Standard library only.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: python3 -I pack.py OUT_DIR name=a.png [name=b.png ...]            writes OUT_DIR/name.ico, one 4-bit image each (a.png#N: cell N of a strip of 16 px cells)
#        python3 -I pack.py --sheet SHEET.png SCALE a.png [b.png ...]      the PNGs side by side, enlarged by SCALE with no smoothing
#
# The PNG reader is the one in kit/art/ico.py, copied because that file packs its command line when it is imported.
import struct
import sys
import zlib

# One palette for every state: index 0 is the transparent colour (black, masked), the rest are the master's flat colours and a few spares.
PALETTE = [
	(0x00, 0x00, 0x00),  # 0: transparent
	(0x0B, 0x16, 0x15),  # 1: the glyph's one-pixel outline
	(0x1D, 0x30, 0x2E),  # 2: spare (was the tile's lit rim)
	(0x3F, 0xD9, 0xB4),  # 3: signal teal
	(0x8F, 0xF0, 0xD8),  # 4: teal highlight
	(0x1F, 0x8A, 0x72),  # 5: teal shade
	(0x8A, 0x9A, 0x98),  # 6: waiting grey
	(0xC9, 0xD3, 0xD1),  # 7: grey highlight
	(0x55, 0x62, 0x5F),  # 8: grey shade
	(0xE9, 0x50, 0x3A),  # 9: microphone red
	(0xFF, 0x9A, 0x85),  # 10: red highlight
	(0x8F, 0x24, 0x1D),  # 11: red shade
	(0xF2, 0xB9, 0x3B),  # 12: error amber
	(0xFF, 0xE0, 0x8A),  # 13: amber highlight
	(0xA8, 0x7A, 0x14),  # 14: amber shade
	(0x07, 0x09, 0x0B),  # 15: spare (unused)
]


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


def cell(rows, number):
	"""The 16 by 16 cell `number` (counting from 0) of a strip of cells side by side."""
	return [row[number * 64 : number * 64 + 64] for row in rows]


def nearest(red, green, blue):
	best, index = None, 1
	for i, (r, g, b) in enumerate(PALETTE[1:], start=1):
		d = (r - red) ** 2 + (g - green) ** 2 + (b - blue) ** 2
		if best is None or d < best:
			best, index = d, i
	return index


def indices(width, height, rows):
	"""The palette index of each pixel (0 where the PNG is mostly transparent), row by row from the top."""
	out = []
	for row in rows:
		line = []
		for x in range(width):
			r, g, b, a = row[x * 4 : x * 4 + 4]
			line.append(0 if a < 128 else nearest(r, g, b))
		out.append(line)
	return out


def icon(width, height, grid):
	"""A .ico of one 4-bit image: the DIB header (height doubled), the palette, the bottom-up pixels, then the bottom-up AND mask."""
	assert width == 16 and height == 16
	header = struct.pack("<IiiHHIIiiII", 40, width, height * 2, 1, 4, 0, 0, 0, 0, 16, 0)
	palette = b"".join(bytes((b, g, r, 0)) for r, g, b in PALETTE)
	xor, mask = b"", b""
	for line in reversed(grid):
		xor += bytes((line[x] << 4) | line[x + 1] for x in range(0, width, 2))
		bits = 0
		for x in range(width):
			bits = (bits << 1) | (1 if line[x] == 0 else 0)
		mask += struct.pack(">HH", bits, 0)
	blob = header + palette + xor + mask
	return struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", width, height, 16, 0, 1, 4, len(blob), 22) + blob


def png(width, height, rows):
	raw = b"".join(b"\x00" + bytes(row) for row in rows)

	def chunk(kind, body):
		return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

	return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def sheet(path, scale, files):
	"""The icons enlarged by `scale` with no smoothing, on three grounds one above the other (an Afterglow Dusk taskbar, mid grey, light), index 0 left transparent."""
	grounds = [(0x12, 0x12, 0x1F, 255), (0x80, 0x80, 0x80, 255), (0xF0, 0xF0, 0xF0, 255)]
	gap = 2
	grids = []
	for f in files:  # a PNG may be a strip of 16 px cells
		w, h, rows = read_png(f)
		grids += [indices(16, h, cell(rows, n)) for n in range(w // 16)]
	band = (16 + 2 * gap) * scale
	width = (len(grids) * 16 + (len(grids) + 1) * gap) * scale
	rows = [[ground] * width for ground in grounds for _ in range(band)]
	for strip in range(len(grounds)):
		for n, grid in enumerate(grids):
			left = (gap + n * (16 + gap)) * scale
			for y, line in enumerate(grid):
				for x, index in enumerate(line):
					if index == 0:
						continue
					colour = PALETTE[index] + (255,)
					for dy in range(scale):
						for dx in range(scale):
							rows[strip * band + (gap + y) * scale + dy][left + x * scale + dx] = colour
	flat = [[v for pixel in row for v in pixel] for row in rows]
	open(path, "wb").write(png(width, band * len(grounds), flat))


if sys.argv[1] == "--sheet":
	sheet(sys.argv[2], int(sys.argv[3]), sys.argv[4:])
else:
	for pair in sys.argv[2:]:
		name, source = pair.split("=", 1)
		source, _, number = source.partition("#")
		w, h, rows = read_png(source)
		if number:
			w, rows = 16, cell(rows, int(number))
		open("%s/%s.ico" % (sys.argv[1], name), "wb").write(icon(w, h, indices(w, h, rows)))
