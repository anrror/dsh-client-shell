# 生成 DSH 办公助手壳的源图标（512x512 PNG）
import os
from PIL import Image, ImageDraw, ImageFont

# 输出到本脚本同级的 src-tauri/icons/app-icon.png（基于脚本位置，不写死绝对路径）
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
OUT_PATH = os.path.join(SCRIPT_DIR, "src-tauri", "icons", "app-icon.png")

SIZE = 512
img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# 圆角矩形背景，蓝→紫渐变
radius = 110
for y in range(SIZE):
    t = y / SIZE
    r = int(59 + (139 - 59) * t)
    g = int(130 + (92 - 130) * t)
    b = int(246 + (246 - 246) * t)
    # 每行画一个圆角矩形的一行
    d.rounded_rectangle([0, y, SIZE - 1, y + 1], radius=radius, fill=(r, g, b, 255))

# 重新处理圆角边缘更平滑：用遮罩
mask = Image.new("L", (SIZE, SIZE), 0)
md = ImageDraw.Draw(mask)
md.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=radius, fill=255)
img.putalpha(mask)

# 文字 "助"
try:
    font = ImageFont.truetype("msyh.ttc", 280)
except Exception:
    try:
        font = ImageFont.truetype("simhei.ttf", 280)
    except Exception:
        font = ImageFont.load_default()
d = ImageDraw.Draw(img)
bbox = d.textbbox((0, 0), "助", font=font)
w = bbox[2] - bbox[0]
h = bbox[3] - bbox[1]
d.text(((SIZE - w) / 2 - bbox[0], (SIZE - h) / 2 - bbox[1]), "助", font=font, fill=(255, 255, 255, 255))

img.save(OUT_PATH)
print("saved app-icon.png ->", OUT_PATH)
