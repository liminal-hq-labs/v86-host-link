# Turns the rendered side image (an 8-bit RGBA PNG) into the 8-bit Windows bitmap SETUP.EXE draws, and checks the contrast of the step caption on it. Standard library only.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: python3 -I render-side.py IN.png OUT.bmp [--caption X0 Y0 X1 Y1] [--min-contrast 7]
#
# The picture is cut to at most 256 colours by median cut and Floyd-Steinberg error diffusion, written bottom-up and uncompressed with its palette (what SetDIBitsToDevice reads
# straight from the file). The caption box (default: the 22 pixel strip 12 pixels above the foot, where SETUP.EXE draws "Step N of M" in white) must keep a contrast of at
# least 7:1 against white, measured on the pixels of the finished bitmap, or the script fails.
import struct
import sys
import zlib


def read_png(path):
	data = open(path, "rb").read()
	assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
	pos, idat, width, height, channels = 8, b"", 0, 0, 4
	while pos < len(data):
		length, kind = struct.unpack(">I4s", data[pos : pos + 8])
		body = data[pos + 8 : pos + 8 + length]
		pos += 12 + length
		if kind == b"IHDR":
			width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
			assert depth == 8 and colour in (2, 6) and interlace == 0, "need 8-bit RGB or RGBA without interlace"
			channels = 4 if colour == 6 else 3
		elif kind == b"IDAT":
			idat += body
	raw = zlib.decompress(idat)
	stride = width * channels
	rows, prev = [], bytearray(stride)
	for y in range(height):
		start = y * (stride + 1)
		filt, line = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
		for i in range(stride):
			left = line[i - channels] if i >= channels else 0
			up = prev[i]
			upleft = prev[i - channels] if i >= channels else 0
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
	return width, height, channels, rows


def median_cut(counts, size):
	"""counts: {(r, g, b): n}. Returns up to `size` palette colours."""
	boxes = [list(counts.items())]
	while len(boxes) < size:
		best, best_score = None, 0
		for i, box in enumerate(boxes):
			if len(box) < 2:
				continue
			spans = [max(c[k] for c, _ in box) - min(c[k] for c, _ in box) for k in range(3)]
			score = max(spans) * sum(n for _, n in box)
			if score > best_score:
				best, best_score = i, score
		if best is None:
			break
		box = boxes.pop(best)
		spans = [max(c[k] for c, _ in box) - min(c[k] for c, _ in box) for k in range(3)]
		axis = spans.index(max(spans))
		box.sort(key=lambda item: item[0][axis])
		half, running = sum(n for _, n in box) / 2, 0
		cut = 1
		for j, (_, n) in enumerate(box):
			running += n
			if running >= half:
				cut = min(max(j + 1, 1), len(box) - 1)
				break
		boxes += [box[:cut], box[cut:]]
	palette = []
	for box in boxes:
		total = sum(n for _, n in box)
		palette.append(tuple(round(sum(c[k] * n for c, n in box) / total) for k in range(3)))
	return palette


def luminance(colour):
	def lin(v):
		v /= 255
		return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4

	r, g, b = (lin(v) for v in colour)
	return 0.2126 * r + 0.7152 * g + 0.0722 * b


def main(argv):
	src, out = argv[1], argv[2]
	width, height, channels, rows = read_png(src)
	caption = (8, height - 34, min(width, 120), height - 10)
	minimum = 7.0
	rest = argv[3:]
	while rest:
		flag = rest.pop(0)
		if flag == "--caption":
			caption = tuple(int(rest.pop(0)) for _ in range(4))
		elif flag == "--min-contrast":
			minimum = float(rest.pop(0))
		else:
			raise SystemExit(f"unknown option {flag}")
	pixels = [[(row[x * channels], row[x * channels + 1], row[x * channels + 2]) for x in range(width)] for row in rows]
	counts = {}
	for row in pixels:
		for colour in row:
			counts[colour] = counts.get(colour, 0) + 1
	if len(counts) <= 256:
		palette = sorted(counts)
	else:
		palette = median_cut(counts, 256)
	cache = {}

	def nearest(colour):
		hit = cache.get(colour)
		if hit is None:
			hit = min(range(len(palette)), key=lambda i: sum((palette[i][k] - colour[k]) ** 2 for k in range(3)))
			cache[colour] = hit
		return hit

	# Floyd-Steinberg, left to right and back, on a copy that holds the carried error.
	work = [[list(c) for c in row] for row in pixels]
	index = [[0] * width for _ in range(height)]
	for y in range(height):
		order = range(width) if y % 2 == 0 else range(width - 1, -1, -1)
		step = 1 if y % 2 == 0 else -1
		for x in order:
			want = tuple(min(255, max(0, round(v))) for v in work[y][x])
			i = nearest(want)
			index[y][x] = i
			err = [want[k] - palette[i][k] for k in range(3)]
			for dx, dy, weight in ((step, 0, 7), (-step, 1, 3), (0, 1, 5), (step, 1, 1)):
				nx, ny = x + dx, y + dy
				if 0 <= nx < width and 0 <= ny < height:
					for k in range(3):
						work[ny][nx][k] += err[k] * weight / 16
	# The caption's contrast against white, on the finished pixels.
	x0, y0, x1, y1 = caption
	brightest = max(luminance(palette[index[y][x]]) for y in range(y0, y1) for x in range(x0, x1))
	contrast = 1.05 / (brightest + 0.05)
	print(f"render-side: {width}x{height}, {len(palette)} colours, caption contrast against white {contrast:.2f}:1 (at least {minimum:g}:1 wanted)")
	if contrast < minimum:
		raise SystemExit("render-side: the caption would be hard to read")
	stride = (width + 3) // 4 * 4
	pixel_bytes = b"".join(bytes(index[y]) + bytes(stride - width) for y in range(height - 1, -1, -1))
	table = b"".join(bytes((b, g, r, 0)) for r, g, b in palette) + bytes(4 * (256 - len(palette)))
	table = table[: 4 * len(palette)]
	offset = 14 + 40 + len(table)
	header = struct.pack("<2sIHHI", b"BM", offset + len(pixel_bytes), 0, 0, offset)
	info = struct.pack("<IiiHHIIiiII", 40, width, height, 1, 8, 0, len(pixel_bytes), 2835, 2835, len(palette), 0)
	open(out, "wb").write(header + info + table + pixel_bytes)
	print(f"render-side: {out}: {offset + len(pixel_bytes)} bytes")


main(sys.argv)
