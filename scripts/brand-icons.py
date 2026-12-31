"""Rebuild Sysora assets from the supplied original. Requires Pillow, NumPy and SciPy."""
from pathlib import Path
import struct
import numpy as np
from scipy import ndimage as nd
from PIL import Image, ImageDraw, ImageFont, ImageEnhance, ImageFilter

root = Path(__file__).resolve().parents[1]
icons = root / "src-tauri/icons"
docs = root / "docs/brand"
docs.mkdir(exist_ok=True)
image = Image.open(root / "作品-20261231-135921627.png").convert("RGBA")
rgba = np.array(image)
alpha = rgba[:, :, 3]
# Remove detached speckles, retaining a feathered edge around the opaque artwork.
core = alpha > 20
alpha[~nd.binary_dilation(core, iterations=3)] = 0
left, top, right, bottom = Image.fromarray(core).getbbox()
width = max(right-left, bottom-top)
x, y = (left+right)//2, (top+bottom)//2
image = Image.fromarray(rgba)
sizes = (16, 20, 24, 32, 48, 64, 128, 256, 512, 1024)
layers = {}
for size in sizes:
    radius = round(width / (1.92 if size <= 32 else 1.84))
    art = image.crop((x-radius, y-radius, x+radius, y+radius))
    # Premultiplied alpha prevents RGB from transparent pixels leaking into the edge.
    art = art.convert("RGBa").resize((size, size), Image.Resampling.LANCZOS).convert("RGBA")
    if size <= 64:
        mask = art.getchannel("A")
        rgb = ImageEnhance.Contrast(art.convert("RGB")).enhance(1.13 if size <= 24 else 1.07)
        rgb = rgb.filter(ImageFilter.UnsharpMask(radius=0.7, percent=40, threshold=4))
        rgb.putalpha(mask.point(lambda a: max(0, min(255, (a-128)*1.09+128))))
        art = rgb
    layers[size] = art
    art.save(icons / f"{size}x{size}.png", optimize=True)
for path, size in [(icons/"icon-source.png",1024),(icons/"icon.png",512),
                   (icons/"128x128@2x.png",256),(root/"public/app-icon.png",256)]:
    path.write_bytes((icons/f"{size}x{size}.png").read_bytes())

# Encode the individually tuned layers, not a resampled copy of the large icon.
frames = [(n,(icons/f"{n}x{n}.png").read_bytes()) for n in sizes if n<=256]
offset = 6 + 16*len(frames)
with (icons/"icon.ico").open("wb") as stream:
    stream.write(struct.pack("<HHH",0,1,len(frames)))
    for n,data in frames:
        stream.write(struct.pack("<BBBBHHII",n%256,n%256,0,0,1,32,len(data),offset))
        offset += len(data)
    for _,data in frames:
        stream.write(data)
ico = Image.open(icons/"icon.ico").ico
assert ico.sizes() == {(n,n) for n,_ in frames}
for n,_ in frames:
    assert ico.getimage((n,n)).tobytes() == layers[n].tobytes()
    assert layers[n].getpixel((n//2,n//2))[3] < 16
preview = Image.new("RGB",(1032,664))
draw = ImageDraw.Draw(preview)
font = ImageFont.truetype("segoeui.ttf",17)
for row,(bg,ink) in enumerate([("#f3f6fa","#273650"),("#141924","#dfe5fc")]):
    y=row*332
    draw.rectangle((0,y,1032,y+332),fill=bg)
    for x,(n,_) in zip([57,154,251,348,445,550,685,881],frames):
        art=layers[n]
        preview.paste(art,(x-n//2,y+149-n//2),art)
        draw.text((x,y+299),f"{n} px",font=font,anchor="mm",fill=ink)
preview.save(docs/"icons.png")
for u,v in [(175,140),(330,140),(170,392),(344,404)]:
    print(layers[512].getpixel((u,v)))
