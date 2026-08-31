#!/usr/bin/env python3
"""把 AI 生成的角色图批量整理成角色包能直接用的素材。

AI 出图有三个通病，这个脚本就是来治它们的：

1. 透明边缘残留半透明杂边 —— 深色桌面上会看到一圈毛边
2. 角色在 1024 画布里位置随机 —— 每个动作站的地方都不一样
3. 每张图里角色大小不一 —— 切换动作时忽大忽小

处理办法：先清杂边，再裁到实际内容，然后**用所有图里最大的那个作为统一基准**
去缩放（不是每张单独 fit，那样只会让大小不一更严重），最后水平居中、垂直贴底
放进目标画布。

用法：
    python tools/prep_sprites.py 原图目录 -o characters/my-pet
    python tools/prep_sprites.py raw/ -o characters/my-pet --size 150x162 --scale 3

依赖：pip install pillow
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

try:
    from PIL import Image
except ImportError:
    sys.exit("需要 Pillow：pip install pillow")


def parse_size(text: str) -> tuple[int, int]:
    try:
        w, h = text.lower().split("x")
        return int(w), int(h)
    except ValueError:
        raise argparse.ArgumentTypeError(f"尺寸要写成 宽x高，比如 150x162（收到 {text!r}）")


def clean_alpha(img: Image.Image, threshold: int) -> Image.Image:
    """把接近全透明的像素压成纯透明，去掉 AI 出图常见的半透明杂边。"""
    img = img.convert("RGBA")
    alpha = img.getchannel("A").point(lambda a: 0 if a < threshold else a)
    img.putalpha(alpha)
    return img


def content_box(img: Image.Image) -> tuple[int, int, int, int] | None:
    """取不透明内容的外接矩形。整张全透明时返回 None。"""
    return img.getchannel("A").getbbox()


def main() -> int:
    ap = argparse.ArgumentParser(
        description="把 AI 生成的角色图整理成统一尺寸、底部对齐的角色包素材",
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    ap.add_argument("src", type=Path, help="原图目录（png / webp）")
    ap.add_argument("-o", "--out", type=Path, required=True, help="输出目录")
    ap.add_argument(
        "--size",
        type=parse_size,
        default=(150, 162),
        help="pack.json 里写的显示尺寸，默认 150x162",
    )
    ap.add_argument(
        "--scale",
        type=int,
        default=3,
        help="实际导出倍率，默认 3（高分屏上更清晰；pack.json 里仍填 --size 的值）",
    )
    ap.add_argument(
        "--headroom",
        type=int,
        default=8,
        help="顶部预留的透明留白（显示尺寸下的像素），给蹦跳动效让位，默认 8",
    )
    ap.add_argument(
        "--alpha-threshold",
        type=int,
        default=24,
        help="低于这个 alpha 的像素直接清成透明，默认 24",
    )
    args = ap.parse_args()

    files = sorted(
        p
        for p in args.src.iterdir()
        if p.suffix.lower() in {".png", ".webp", ".jpg", ".jpeg"}
    )
    if not files:
        return err(f"{args.src} 里没找到图片")

    # 第一遍：清杂边 + 量出每张图的内容有多大
    loaded: list[tuple[Path, Image.Image, tuple[int, int, int, int]]] = []
    for path in files:
        img = clean_alpha(Image.open(path), args.alpha_threshold)
        box = content_box(img)
        if box is None:
            print(f"  跳过 {path.name}：整张都是透明的")
            continue
        loaded.append((path, img, box))

    if not loaded:
        return err("所有图片都是空的，没东西可处理")

    # 关键一步：所有动作共用同一个缩放基准，否则切换动作时角色会忽大忽小。
    # 基准取「内容最高的那张」，让它刚好填满可用高度，其余按同一比例缩。
    tallest = max(box[3] - box[1] for _, _, box in loaded)
    widest = max(box[2] - box[0] for _, _, box in loaded)

    out_w = args.size[0] * args.scale
    out_h = args.size[1] * args.scale
    headroom = args.headroom * args.scale
    avail_h = out_h - headroom
    avail_w = out_w

    ratio = min(avail_h / tallest, avail_w / widest)

    args.out.mkdir(parents=True, exist_ok=True)
    print(f"统一缩放基准：最高内容 {tallest}px、最宽 {widest}px -> 比例 {ratio:.3f}")
    print(f"输出画布：{out_w}x{out_h}（显示尺寸 {args.size[0]}x{args.size[1]} @{args.scale}x）\n")

    for path, img, box in loaded:
        cropped = img.crop(box)
        new_w = max(1, round(cropped.width * ratio))
        new_h = max(1, round(cropped.height * ratio))
        resized = cropped.resize((new_w, new_h), Image.LANCZOS)

        canvas = Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0))
        # 水平居中、垂直贴底：宠物是底部对齐的，脚必须落在画布下沿
        canvas.paste(resized, ((out_w - new_w) // 2, out_h - new_h), resized)

        dst = args.out / f"{path.stem}.png"
        canvas.save(dst, "PNG", optimize=True)
        kb = dst.stat().st_size / 1024
        flag = "  ⚠ 偏大" if kb > 500 else ""
        print(f"  {path.name:24s} -> {dst.name:20s} {new_w}x{new_h}  {kb:6.1f} KB{flag}")

    print(f"\n完成，共 {len(loaded)} 个动作 -> {args.out}")
    print(f"记得在 pack.json 里写 \"size\": [{args.size[0]}, {args.size[1]}]")
    return 0


def err(msg: str) -> int:
    print(f"错误：{msg}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
