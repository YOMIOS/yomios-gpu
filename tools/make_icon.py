"""生成 assets/icon.ico（纯标准库，无第三方依赖）。

用法: python tools/make_icon.py assets/icon.ico
图标内容: 蓝紫渐变圆角方块 + 白色显卡卡片 + 两个风扇圆 + 金色金手指。
"""

import math
import struct
import sys


def sd_round_rect(x, y, cx, cy, hw, hh, r):
    dx = abs(x - cx) - (hw - r)
    dy = abs(y - cy) - (hh - r)
    outside = math.hypot(max(dx, 0.0), max(dy, 0.0))
    inside = min(max(dx, dy), 0.0)
    return outside + inside - r


def sd_circle(x, y, cx, cy, r):
    return math.hypot(x - cx, y - cy) - r


def lerp(a, b, t):
    return a + (b - a) * t


def sample(x, y, size):
    """返回 (r, g, b, a)，x/y 为 0..1 的归一化坐标。"""
    s = size
    # 背景圆角方块
    d_bg = sd_round_rect(x * s, y * s, s * 0.5, s * 0.5, s * 0.5, s * 0.5, s * 0.22)
    if d_bg > 0:
        return (0, 0, 0, 0)

    t = y
    r = lerp(0x38, 0x1B, t)
    g = lerp(0x7B, 0x2F, t)
    b = lerp(0xF5, 0x7A, t)
    color = (r, g, b, 255)

    # 金手指
    d_gold = sd_round_rect(x * s, y * s, s * 0.5, s * 0.70, s * 0.17, s * 0.035, s * 0.015)
    if d_gold <= 0:
        color = (0xF5, 0xC5, 0x42, 255)

    # 显卡卡片
    d_card = sd_round_rect(x * s, y * s, s * 0.5, s * 0.47, s * 0.36, s * 0.20, s * 0.07)
    if d_card <= 0:
        color = (0xF7, 0xF9, 0xFC, 255)
        # 两个风扇
        for cx in (0.36, 0.64):
            d_fan = sd_circle(x * s, y * s, s * cx, s * 0.47, s * 0.105)
            if d_fan <= 0:
                color = (0x1B, 0x23, 0x33, 255)
                d_hub = sd_circle(x * s, y * s, s * cx, s * 0.47, s * 0.035)
                if d_hub <= 0:
                    color = (0x38, 0x7B, 0xF5, 255)

    return color


def render(size, ss=3):
    """超采样渲染，返回 BGRA 字节（自下而上）。"""
    rows = []
    for py in range(size):
        row = bytearray()
        for pxx in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(ss):
                for sx in range(ss):
                    x = (pxx + (sx + 0.5) / ss) / size
                    y = (py + (sy + 0.5) / ss) / size
                    r, g, b, a = sample(x, y, size)
                    acc[0] += r * a
                    acc[1] += g * a
                    acc[2] += b * a
                    acc[3] += a
            total = ss * ss
            alpha = acc[3] / total
            if alpha > 0:
                r = acc[0] / acc[3]
                g = acc[1] / acc[3]
                b = acc[2] / acc[3]
            else:
                r = g = b = 0.0
            row += bytes(
                (
                    int(max(0, min(255, b))),
                    int(max(0, min(255, g))),
                    int(max(0, min(255, r))),
                    int(max(0, min(255, alpha))),
                )
            )
        rows.append(bytes(row))
    # BMP 存储为自下而上
    return b"".join(reversed(rows))


def build_ico(sizes=(16, 32, 48, 64, 128, 256)):
    images = []
    for size in sizes:
        xor = render(size)
        mask_row_bytes = ((size + 31) // 32) * 4
        and_mask = b"\x00" * (mask_row_bytes * size)
        header = struct.pack(
            "<IiiHHIIiiII",
            40,          # biSize
            size,        # biWidth
            size * 2,    # biHeight (XOR + AND)
            1,           # biPlanes
            32,          # biBitCount
            0,           # biCompression
            len(xor) + len(and_mask),
            0,
            0,
            0,
            0,
        )
        images.append((size, header + xor + and_mask))

    out = bytearray(struct.pack("<HHH", 0, 1, len(images)))
    offset = 6 + 16 * len(images)
    for size, data in images:
        out += struct.pack(
            "<BBBBHHII",
            size if size < 256 else 0,
            size if size < 256 else 0,
            0,
            0,
            1,
            32,
            len(data),
            offset,
        )
        offset += len(data)
    for _, data in images:
        out += data
    return bytes(out)


if __name__ == "__main__":
    target = sys.argv[1] if len(sys.argv) > 1 else "assets/icon.ico"
    data = build_ico()
    with open(target, "wb") as f:
        f.write(data)
    print(f"wrote {target} ({len(data)} bytes)")
