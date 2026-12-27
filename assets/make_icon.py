"""由 SVG 產生 .ico。需要 Pillow 與 resvg-py。

shrimp-dark.ico   白蝦，給深色模式的輸入法清單
shrimp-light.ico  黑蝦，給淺色模式
setup.ico         有描邊的版本（outline.svg），給安裝檔與已安裝的應用程式。
                  這些地方不會跟著深淺色換圖示，所以兩種背景都要看得見
Ushiamy.icns      有底色的版本（setup.svg），給 macOS
menu.png、@2x     macOS 選單列圖示，系統會自動配合深淺色上色
"""
import io
from pathlib import Path

import resvg_py
from PIL import Image

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
HERE = Path(__file__).parent


def render(svg: str, pixels: int) -> Image.Image:
    return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_string=svg, width=pixels, height=pixels)))).convert("RGBA")


def fill_canvas(image: Image.Image) -> Image.Image:
    """裁掉四周空白並置中成正方形，讓圖案撐滿整個圖示。"""
    image = image.crop(image.getbbox())
    side = max(image.size)
    canvas = Image.new("RGBA", (side, side))
    canvas.paste(image, ((side - image.width) // 2, (side - image.height) // 2))
    return canvas


def save(name: str, master: Image.Image, color=None):
    images = []
    for size in SIZES:
        image = master.resize((size, size), Image.LANCZOS)
        if color:  # 只留 alpha、顏色統一，縮小時邊緣才不會變髒
            solid = Image.new("RGBA", image.size, color)
            solid.putalpha(image.getchannel("A"))
            image = solid
        images.append(image)
    images[-1].save(HERE / name, sizes=[(s, s) for s in SIZES], append_images=images[:-1])


if __name__ == "__main__":
    shrimp = fill_canvas(render((HERE / "shrimp.svg").read_text(), 2048))
    save("shrimp-dark.ico", shrimp, "#FFFFFF")
    save("shrimp-light.ico", shrimp, "#1A1A1A")
    save("setup.ico", fill_canvas(render((HERE / "outline.svg").read_text(), 2048)))
    render((HERE / "setup.svg").read_text(), 1024).save(HERE / "Ushiamy.icns")
    for name, size in [("menu.png", 16), ("menu@2x.png", 32)]:
        icon = Image.new("RGBA", (size, size), "#000000")
        icon.putalpha(shrimp.resize((size, size), Image.LANCZOS).getchannel("A"))
        icon.save(HERE / name)
