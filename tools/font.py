# Builds src/desk/font.bin, the glyph atlas the window draws its text with (python3 tools/font.py; needs Pillow and fontTools).
# The glyphs are DejaVu Sans Mono (Bitstream Vera / DejaVu licence: free to use and embed), the few it lacks from DejaVu
# Sans, the emoji (🚗 🕷 🚀) from Noto Color Emoji as silhouettes. Format (little endian):
#   b"SPF1", cell w u16, cell h u16, baseline u16, count u32, codepoints u32 × count,
#   then the glyphs one after another, cell w × cell h bytes of coverage each, run-length coded: 0, n = n zero bytes.
import struct, sys
from PIL import Image, ImageDraw, ImageFont
from fontTools.ttLib import TTFont

D = '/usr/share/fonts/truetype/dejavu/'
MONO, SANS, EMOJI = D + 'DejaVuSansMono.ttf', D + 'DejaVuSans.ttf', '/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf'
W, H, SIZE = 20, 40, 32
mono, sans = ImageFont.truetype(MONO, SIZE), ImageFont.truetype(SANS, SIZE)
asc, desc = mono.getmetrics()
base = (H - (asc + desc)) // 2 + asc
cmap_m = TTFont(MONO).getBestCmap()
cmap_s = TTFont(SANS).getBestCmap()
ranges = [(0x20, 0x7E), (0xA0, 0x17F), (0x370, 0x3CF), (0x400, 0x45F), (0x2010, 0x2044), (0x20AC, 0x20AC), (0x2190, 0x21FF),
          (0x2200, 0x22FF), (0x2300, 0x23FF), (0x2500, 0x25FF), (0x2600, 0x26FF), (0x2700, 0x27BF)]
cps = sorted({c for a, b in ranges for c in range(a, b + 1) if c in cmap_m or c in cmap_s})
emoji = [0x1F697, 0x1F577, 0x1F680]
out, codes = bytearray(), []

def rle(px):
    o, i = bytearray(), 0
    while i < len(px):
        if px[i] == 0:
            n = 1
            while i + n < len(px) and px[i + n] == 0 and n < 255:
                n += 1
            o += bytes([0, n]); i += n
        else:
            o.append(px[i]); i += 1
    return o

for c in cps:
    f = mono if c in cmap_m else sans
    im = Image.new('L', (W, H), 0)
    d = ImageDraw.Draw(im)
    ch = chr(c)
    w = f.getlength(ch)
    if c in range(0x2500, 0x25A0) and f is mono:
        # box drawing and blocks touch the cell's edges: drawn into the full cell height
        big = Image.new('L', (W, asc + desc), 0)
        ImageDraw.Draw(big).text(((W - w) / 2, 0), ch, font=f, fill=255)
        im = big.resize((W, H), Image.BILINEAR)
    else:
        scale = min(1.0, W / max(w, 1))
        if scale < 0.999:
            big = Image.new('L', (int(w) + 2, H), 0)
            ImageDraw.Draw(big).text((1, base), ch, font=f, fill=255, anchor='ls')
            big = big.resize((W, H), Image.BILINEAR)
            im = big
        else:
            d.text(((W - w) / 2, base), ch, font=f, fill=255, anchor='ls')
    codes.append(c); out += rle(im.tobytes())
try:
    ef = ImageFont.truetype(EMOJI, 109)
    for c in emoji:
        e = Image.new('RGBA', (136, 128), (0, 0, 0, 0))
        ImageDraw.Draw(e).text((0, 0), chr(c), font=ef, embedded_color=True)
        e = e.crop(e.getbbox()).resize((W, W), Image.LANCZOS)
        im = Image.new('L', (W, H), 0)
        im.paste(e.getchannel('A'), (0, base - W + 3))
        codes.append(c); out += rle(im.tobytes())
except Exception as ex:
    print('no emoji:', ex, file=sys.stderr)
head = b'SPF1' + struct.pack('<HHHI', W, H, base, len(codes)) + struct.pack('<%dI' % len(codes), *codes)
open(sys.argv[1] if len(sys.argv) > 1 else 'src/desk/font.bin', 'wb').write(head + out)
print(len(codes), 'glyphs,', len(head) + len(out), 'bytes')
