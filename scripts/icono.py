from PIL import Image, ImageDraw
import sys

S = 1024
k = 4
im = Image.new("RGBA", (S * k, S * k), (0, 0, 0, 0))
d = ImageDraw.Draw(im)
d.rounded_rectangle([0, 0, S * k - 1, S * k - 1], radius=220 * k, fill=(0, 0, 0, 255))
w = 62 * k
cx = S * k // 2
d.rounded_rectangle([cx - 150 * k, 190 * k, cx + 150 * k, 600 * k], radius=150 * k, outline=(255, 255, 255, 255), width=w)
d.arc([cx - 255 * k, 330 * k, cx + 255 * k, 760 * k], start=0, end=180, fill=(255, 255, 255, 255), width=w)
d.line([cx, 735 * k, cx, 860 * k], fill=(255, 255, 255, 255), width=w)
d.line([cx - 130 * k, 860 * k, cx + 130 * k, 860 * k], fill=(255, 255, 255, 255), width=w)
im = im.resize((S, S), Image.LANCZOS)
im.save(sys.argv[1])
