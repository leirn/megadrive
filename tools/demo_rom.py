#!/usr/bin/env python3
# Usage: tools/demo_rom.py demo.bin
#
# Builds a small Mega Drive demo cartridge: gradient background on plane B,
# text on plane A, a sprite, and a VINT handler that scrolls plane B.
import struct, sys
rom = bytearray(0x8000)
def long(a, v): rom[a:a+4] = struct.pack('>I', v)
def words(a, ws):
    for i, w in enumerate(ws): rom[a+2*i:a+2*i+2] = struct.pack('>H', w & 0xffff)
long(0, 0x00fffe00); long(4, 0x200)
for v in range(2, 64): long(v*4, 0x1f00)
long(30*4, 0x1e00)                         # VINT
rom[0x100:0x110] = b'SEGA MEGA DRIVE '
rom[0x150:0x150+16] = b'RUST DEMO       '
rom[0x1f0] = ord('U')
words(0x1f00, [0x4e72, 0x2700])            # stray exception: STOP

CTRL, DATA = 0xc00004, 0xc00000
code = []
def mw(v, a): code.extend([0x33fc, v, a >> 16, a & 0xffff])
def reg(r, v): mw(0x8000 | r << 8 | v, CTRL)
def dma(src, words_, dest_cmd):            # dest_cmd: (first, second) without DMA bit
    reg(19, words_ & 0xff); reg(20, words_ >> 8)
    s = src >> 1
    reg(21, s & 0xff); reg(22, (s >> 8) & 0xff); reg(23, (s >> 16) & 0x7f)
    mw(dest_cmd[0], CTRL); mw(dest_cmd[1] | 0x80, CTRL)
def vram(a): return (0x4000 | (a & 0x3fff), a >> 14)
CRAM0 = (0xc000, 0)

for r, v in [(0,0x04),(1,0x14),(2,0x30),(3,0x2c),(4,0x07),(5,0x78),(7,0x00),
             (10,0xff),(11,0x00),(12,0x81),(13,0x3f),(15,0x02),(16,0x01),(17,0),(18,0)]:
    reg(r, v)

TILES, PAL, MAPA, MAPB, SPR = 0x2000, 0x3000, 0x4000, 0x5000, 0x6000
# Palettes: line 0 gradient blues, line 1 text white, line 2 sprite
pal = [0]*64
for i in range(1, 16): pal[i] = ((i//2) << 9) | ((i//4) << 5)          # blues
pal[16+1] = 0x0eee; pal[16+2] = 0x0888
pal[32+1] = 0x000e; pal[32+2] = 0x00ae; pal[32+3] = 0x0eee
words(PAL, pal)
# Tiles: 1-15 solid gradient colours, 16.. font glyphs (palette 1), 60 ball
tiles = bytearray(32*64)
for c in range(1, 16):
    for b in range(32): tiles[c*32+b] = c*0x11
font = {
 'R':["1110","1001","1001","1110","1010","1001","1001"],
 'U':["1001","1001","1001","1001","1001","1001","0110"],
 'S':["0111","1000","1000","0110","0001","0001","1110"],
 'T':["11111","00100","00100","00100","00100","00100","00100"],
 'M':["10001","11011","10101","10101","10001","10001","10001"],
 'E':["1111","1000","1000","1110","1000","1000","1111"],
 'G':["0111","1000","1000","1011","1001","1001","0111"],
 'A':["0110","1001","1001","1111","1001","1001","1001"],
 'D':["1110","1001","1001","1001","1001","1001","1110"],
 'I':["111","010","010","010","010","010","111"],
 'V':["10001","10001","10001","10001","01010","01010","00100"],
 ' ':["0"]*7,
}
glyph_tile = {}
for n, (ch, rows) in enumerate(font.items()):
    t = 16 + n; glyph_tile[ch] = t
    for y, row in enumerate(rows):
        px = [0]*8
        for x, bit in enumerate(row):
            if bit == '1': px[x+1] = 1
        for x in range(0, 8, 2):
            tiles[t*32 + y*4 + x//2] = (px[x] << 4) | px[x+1]
ball = ["00111100","01222210","12233221","12233221","12222221","12222221","01222210","00111100"]
for y, row in enumerate(ball):
    for x in range(0, 8, 2):
        tiles[60*32 + y*4 + x//2] = (int(row[x]) << 4) | int(row[x+1])
rom[TILES:TILES+len(tiles)] = tiles
# Plane B: diagonal gradient bands, 64x32
mb = []
for y in range(32):
    for x in range(64): mb.append(1 + ((x + y) // 4) % 15)
words(MAPB, mb)
# Plane A: text on row 12, centred, palette 1, high priority
ma = [0]*(64*32)
text = "RUST MEGA DRIVE"
x0 = (40 - len(text)) // 2
for i, ch in enumerate(text):
    ma[12*64 + x0 + i] = 0x8000 | 0x2000 | glyph_tile[ch]
words(MAPA, ma)
# Sprites: three balls, palette 2, linked
spr = []
for i, (x, y) in enumerate([(60, 40), (140, 150), (250, 70)]):
    link = i + 1 if i < 2 else 0
    spr += [128 + y, link, 0x4000 | 60, 128 + x]
words(SPR, spr)

dma(PAL, 64, CRAM0)
dma(TILES, len(tiles)//2, vram(0))
dma(MAPA, 64*32, vram(0xc000))
dma(MAPB, 64*32, vram(0xe000))
dma(SPR, len(spr), vram(0xf000))
reg(1, 0x64)                         # display on, VINT on
code += [0x46fc, 0x2000]             # enable interrupts
code += [0x60fe]                     # loop
words(0x200, code)
assert 0x200 + 2*len(code) < 0x1e00
# VINT: scroll plane B one pixel per frame: ADDQ.w #1,$FF0000 ; write HSCROLL B
vint = [0x5279, 0x00ff, 0x0000]                 # ADDQ.w #1,($FF0000)
vint += [0x33fc, 0x7c02, 0x00c0, 0x0004]        # VRAM write 0xFC02 (first word)
vint += [0x33fc, 0x0003, 0x00c0, 0x0004]        #   second word (addr bits 15-14 = 3)
vint += [0x33f9, 0x00ff, 0x0000, 0x00c0, 0x0000] # MOVE.w ($FF0000),DATA
vint += [0x4e73]
words(0x1e00, vint)
open(sys.argv[1], 'wb').write(rom)
