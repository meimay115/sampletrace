"""Noto Sans CJK 묶음에서 이 프로그램이 쓰는 일본어, 한국어, 중국어(간체) 얼굴만 남겨 줄입니다.
쓰는 법: python3 subset.py NotoSansCJK-Bold.ttc 결과.ttc   (fonttools 필요)
"""
import sys
from fontTools import subset
from fontTools.ttLib import TTCollection

src, out = sys.argv[1:]
col = TTCollection(src)


def codec(name, lead, trail):
    s = set()
    for a in lead:
        for b in trail:
            try:
                s.add(ord(bytes([a, b]).decode(name)))
            except (UnicodeDecodeError, TypeError):
                pass
    return s


hi = range(0xA1, 0xFF)
# 일본어 얼굴: 기본 한자 전부와 한글, 가나, 기호. 확장 한자와 쓰지 않는 구역은 뺌
jp = [c for c in range(0x20, 0x10000) if not (0x3400 <= c < 0x4DC0 or 0xE000 <= c < 0xF900)]
jp += list(range(0x1F100, 0x1F200))
kr = codec("euc_kr", hi, hi) | set(range(0x1100, 0x1200)) | set(range(0x3000, 0x3400)) | set(range(0xAC00, 0xD7B0)) | set(range(0x20, 0x250))
sc = codec("gb2312", hi, hi) | set(range(0x20, 0x250)) | set(range(0x3000, 0x3400))
glyphs = set()
for font, chars in zip(col.fonts, (jp, kr, sc)):
    cmap = font.getBestCmap()
    glyphs |= {cmap[c] for c in chars if c in cmap}

o = subset.Options()
o.layout_features = ["ccmp", "kern", "liga", "calt", "mark", "mkmk", "ljmo", "vjmo", "tjmo"]
o.layout_closure = False
o.hinting = False
o.name_IDs = [0, 1, 2, 3, 4, 6, 13, 14]
o.drop_tables += ["vhea", "vmtx", "VORG", "BASE"]
o.notdef_outline = True
col.fonts = col.fonts[:3]
for font in col.fonts:
    s = subset.Subsetter(o)
    s.populate(glyphs=glyphs)
    s.subset(font)
col.save(out, shareTables=True)
print(len(glyphs), "자")
