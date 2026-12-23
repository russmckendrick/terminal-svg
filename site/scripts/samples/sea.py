"""The sea at sunset, in half blocks and true colour. It ends where it began."""
import math, sys, time
W, H, FRAMES = 64, 34, 40
SKY = [(38, 24, 58), (58, 30, 74), (92, 40, 86), (134, 52, 88), (178, 68, 82), (214, 92, 72), (236, 126, 70), (248, 168, 84)]
SEA = [(18, 30, 62), (24, 44, 84), (32, 64, 108), (46, 90, 132), (74, 122, 152), (240, 150, 84), (255, 206, 120)]
HORIZON, SUN = 18, (32, 14, 7.2)

def pixel(x, y, t):
    if y < HORIZON:
        d = math.hypot((x - SUN[0]) * 0.92, y - SUN[1])
        if d < SUN[2]: return (255, 226, 150) if y < 12 else (255, 196, 110)
        glow = max(0, 1 - d / 26)
        return SKY[min(7, int(y / HORIZON * 6 + glow * 2.2))]
    deep = (y - HORIZON) / (H - HORIZON)
    wave = math.sin(x * (0.42 - deep * 0.26) + t + y * 1.7) + math.sin(x * 0.13 - 2 * t + y * 0.9) * 0.8
    if abs(x - SUN[0]) < 3 + deep * 11 and wave > 0.35 + deep * 0.5: return SEA[6 if wave > 1.15 else 5]
    return SEA[max(0, min(4, int(3.4 - deep * 3 + wave * 0.9)))]

sys.stdout.write("\x1b[2J\x1b[?25l")
before = {}
for f in range(FRAMES):
    t, frame = f / FRAMES * math.tau, ""
    for y in range(0, H, 2):
        last, out = None, ""
        for x in range(W):
            a, b = pixel(x, y, t), pixel(x, y + 1, t)
            if (a, b) != last: out += "\x1b[38;2;%d;%d;%d;48;2;%d;%d;%dm" % (a + b)
            out += " " if a == b else "▀"
            last = (a, b)
        if before.get(y) != out: frame += f"\x1b[{y // 2 + 1}H{out}\x1b[0m"
        before[y] = out
    sys.stdout.write(frame); sys.stdout.flush(); time.sleep(0.12)
