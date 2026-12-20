import os
import sys
from PIL import Image, ImageDraw

SRC = sys.argv[1] if len(sys.argv) > 1 else None
if not SRC or not os.path.exists(SRC):
    raise SystemExit('need source image path')

OUT_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)))
img = Image.open(SRC).convert('RGBA')
w, h = img.size
print('source', w, 'x', h)

# 正方裁切（居中）
side = min(w, h)
left = (w - side) // 2
top = (h - side) // 2
img = img.crop((left, top, left + side, top + side))

# 缩到 1024 再套圆角（圆角半径约 22%，贴近 Win11 应用图标观感）
S = 1024
big = img.resize((S, S), Image.LANCZOS)
mask = Image.new('L', (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=int(S * 0.22), fill=255)
rounded = Image.new('RGBA', (S, S), (0, 0, 0, 0))
rounded.paste(big, (0, 0), mask)

rounded.save(os.path.join(OUT_DIR, 'sanasta_icon.png'))
rounded.resize((256, 256), Image.LANCZOS).save(os.path.join(OUT_DIR, 'sanasta_icon_256.png'))

# 多尺寸 ico（PIL 会用 BMP 存小尺寸、PNG 存大尺寸，Windows/rcedit 都认）
sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
rounded.save(os.path.join(OUT_DIR, 'sanasta.ico'), format='ICO', sizes=sizes)
print('icon written: sanasta.ico / sanasta_icon.png / sanasta_icon_256.png')

# 顺带生成壁纸用的方形 512（给文档截图用）
rounded.resize((512, 512), Image.LANCZOS).save(os.path.join(OUT_DIR, 'sanasta_icon_512.png'))
