#!/usr/bin/env python3
"""柠檬影视库图标：深色底小电视，屏幕里是一枚柠檬切片（右下一瓣为 LemonIT 绿）。

改图标只改这个脚本里的几何参数，然后运行（macOS，需要 rsvg-convert、Pillow、iconutil）：
    python3 scripts/brand/gen-brand.py
生成 assets/icon/ 下全部文件（入库）：
    LemonTVs.svg            主图标（圆角深色底，Linux / 通用）
    png/<尺寸>.png           16～1024
    mark.svg / mark-<32|64|128>.png  界面里用的标志（同主图标）
    AppIcon.icns            macOS（按 Apple 图标栅格：1024 画布里 824 的圆角方块）
    LemonTVs.ico            Windows（16～256 多尺寸）
"""
import math, os, shutil, subprocess, sys, tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "assets", "icon")
Y, G, SEAM = "#FFE73C", "#5AD94C", "#191C22"
BG_TOP, BG_BOTTOM = "#262B33", "#14171C"


def wedge(cx, cy, r, a0, a1, gap, fill, round_=12):
    """柠檬瓣：两条边各向内缩 gap/2 留出缝，外沿是圆弧，描边做小圆角。"""
    m, half = (a0 + a1) / 2, (a1 - a0) / 2
    d = (gap / 2) / math.sin(math.radians(half))
    ax, ay = cx + d * math.cos(math.radians(m)), cy + d * math.sin(math.radians(m))

    def end(a, sign):
        nx, ny = -math.sin(math.radians(a)) * sign, math.cos(math.radians(a)) * sign
        ox, oy = cx + nx * gap / 2, cy + ny * gap / 2
        ux, uy = math.cos(math.radians(a)), math.sin(math.radians(a))
        bx, by = ox - cx, oy - cy
        t = -(bx * ux + by * uy) + math.sqrt((bx * ux + by * uy) ** 2 - (bx * bx + by * by - r * r))
        return ox + t * ux, oy + t * uy

    p0, p1 = end(a0, 1), end(a1, -1)
    return (f'<path d="M{ax:.1f} {ay:.1f} L{p0[0]:.1f} {p0[1]:.1f} A{r} {r} 0 0 1 {p1[0]:.1f} {p1[1]:.1f} Z" '
            f'fill="{fill}" stroke="{fill}" stroke-width="{round_}" stroke-linejoin="round"/>')


def art():
    """1024 画布上的图形（不含底色）"""
    s = f'<g stroke="{Y}" stroke-width="40" stroke-linecap="round" fill="none"><path d="M512 302 L392 180"/><path d="M512 302 L622 214"/></g>'
    s += f'<rect x="176" y="300" width="672" height="492" rx="104" fill="{Y}"/>'
    s += f'<rect x="324" y="806" width="84" height="38" rx="19" fill="{Y}"/><rect x="616" y="806" width="84" height="38" rx="19" fill="{Y}"/>'
    s += f'<rect x="236" y="360" width="552" height="372" rx="60" fill="{SEAM}"/>'
    cx, cy, r = 512, 546, 138
    s += f'<circle cx="{cx}" cy="{cy}" r="{r + 22}" fill="{Y}"/><circle cx="{cx}" cy="{cy}" r="{r + 6}" fill="{SEAM}"/>'
    for i in range(6):
        a0 = -30 + i * 60
        s += wedge(cx, cy, r - 6, a0, a0 + 60, 24, G if i == 1 else Y)
    return s


def svg(inset=0, radius=230):
    """inset>0 时把整个图标缩进画布（macOS 栅格）"""
    size = 1024 - 2 * inset
    k = size / 1024
    grad = (f'<defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{BG_TOP}"/>'
            f'<stop offset="1" stop-color="{BG_BOTTOM}"/></linearGradient></defs>')
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">{grad}'
            f'<g transform="translate({inset} {inset}) scale({k:.6f})">'
            f'<rect width="1024" height="1024" rx="{radius}" fill="url(#bg)"/>{art()}</g></svg>')


def render(svg_path, png_path, px):
    subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(px), svg_path, "-o", png_path], check=True)


def main():
    from PIL import Image
    os.makedirs(os.path.join(OUT, "png"), exist_ok=True)
    main_svg = os.path.join(OUT, "LemonTVs.svg")
    open(main_svg, "w").write(svg())
    shutil.copyfile(main_svg, os.path.join(OUT, "mark.svg"))
    for px in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        render(main_svg, os.path.join(OUT, "png", f"{px}.png"), px)
    for px in (32, 64, 128):
        render(main_svg, os.path.join(OUT, f"mark-{px}.png"), px)
    # Windows ico
    imgs = [Image.open(os.path.join(OUT, "png", f"{px}.png")).convert("RGBA") for px in (256, 128, 64, 48, 32, 24, 16)]
    imgs[0].save(os.path.join(OUT, "LemonTVs.ico"), sizes=[(i.width, i.height) for i in imgs], append_images=imgs[1:])
    # macOS icns：824/1024 圆角方块（圆角约 185）
    tmp = tempfile.mkdtemp()
    mac_svg = os.path.join(tmp, "mac.svg")
    open(mac_svg, "w").write(svg(inset=100, radius=230))
    iconset = os.path.join(tmp, "AppIcon.iconset")
    os.makedirs(iconset)
    for base in (16, 32, 128, 256, 512):
        render(mac_svg, os.path.join(iconset, f"icon_{base}x{base}.png"), base)
        render(mac_svg, os.path.join(iconset, f"icon_{base}x{base}@2x.png"), base * 2)
    if shutil.which("iconutil"):
        subprocess.run(["iconutil", "-c", "icns", iconset, "-o", os.path.join(OUT, "AppIcon.icns")], check=True)
    else:
        print("没有 iconutil（非 macOS），跳过 AppIcon.icns", file=sys.stderr)
    render(mac_svg, os.path.join(OUT, "AppIcon-1024.png"), 1024)
    shutil.rmtree(tmp)
    print("已生成", OUT)


if __name__ == "__main__":
    main()
