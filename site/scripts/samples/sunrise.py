"""Types a headline, raises a red sun behind it, then lets the water move."""
import math, os, sys, time
W, H = os.get_terminal_size().columns, os.get_terminal_size().lines * 2
# Six rows each, two blocks to a row, so that every edge falls between characters
FONT = {
    "R": "#####. ##..## ##..## #####. ##.##. ##..##", "E": "###### ##.... #####. ##.... ##.... ######", "C": "###### ##..## ##.... ##.... ##..## ######",
    "O": "###### ##..## ##..## ##..## ##..## ######", "D": "#####. ##..## ##..## ##..## ##..## #####.", "Y": "##..## ##..## ###### ..##.. ..##.. ..##..",
    "U": "##..## ##..## ##..## ##..## ##..## ######", "T": "###### ..##.. ..##.. ..##.. ..##.. ..##..", "M": "########## ##..##..## ##..##..## ##..##..## ##......## ##......##",
    "I": "## ## ## ## ## ##", "N": "###### ##..## ##..## ##..## ##..## ##..##", "A": "###### ##..## ##..## ###### ##..## ##..##",
    "L": "##.... ##.... ##.... ##.... ##.... ######", " ": "... ... ... ... ... ...",
}
WIDE = W > 90
LINES, TOP, HORIZON = (["RECORD YOUR", "TERMINAL"], 8, 43) if WIDE else (["RECORD", "YOUR", "TERMINAL"], 22, 77)
SUN = (W / 2, HORIZON - (14 if WIDE else 22), 18 if WIDE else 25)
SKY = [(20, 16, 44), (32, 21, 62), (52, 28, 78), (82, 37, 88), (120, 48, 88), (160, 62, 82)]
DARK, SEA, RED, CREAM = (13, 12, 22), (17, 18, 46), (240, 88, 62), (255, 247, 228)
STARS = [((i * 37 + 11) % W, (i * i * 7 + i * 5) % (HORIZON - 14)) for i in range(W // 4)]

# Where each letter's blocks are, and where the cursor stands after it
letters, stops, gap = [], [], 2 if WIDE else 1
for n, line in enumerate(LINES):
    wide = sum(len(FONT[c].split()[0]) + gap for c in line) - gap + (6 + gap) * (line == LINES[-1])
    x, y = (W - wide) // 2, TOP + n * 16
    for c in line:
        rows = FONT[c].split()
        letters.append({(x + i, y + j * 2 + k) for j, r in enumerate(rows) for i, v in enumerate(r) for k in (0, 1) if v == "#"})
        x += len(rows[0]) + gap
        stops.append((x, y))

mix = lambda a, b, k: tuple(round(p + (q - p) * k) for p, q in zip(a, b))
write = lambda s: (sys.stdout.write(s), sys.stdout.flush())
before = {}

def draw(lit, typed, cursor, t):
    ink = set().union(*letters[:typed]) if typed else set()
    cx, cy = stops[max(0, typed - 1)]
    if cursor: ink |= {(cx + i, cy + j) for i in range(6) for j in range(12)}
    sky = [mix(DARK, c, lit) for c in SKY]
    sun = SUN[1] + (1 - lit) * (SUN[2] + HORIZON - SUN[1])
    stars = {s for i, s in enumerate(STARS) if (i + int(t / math.tau * 6)) % 6}

    def scene(x, y):
        if (x, y) in ink: return CREAM
        d = math.hypot(x + 0.5 - SUN[0], y + 0.5 - sun)
        if d < SUN[2]: return RED
        if (x, y) in stars and d > SUN[2] + 9: return mix(DARK, (150, 130, 170), 0.35 + lit * 0.4)
        return sky[min(5, int(y / HORIZON * 4.2 + max(0, 1 - d / (SUN[2] * 2.3)) * 2.6 * lit))]

    def water(x, y):
        deep = y - HORIZON
        if deep > 38: return DARK if math.sin(x * 0.17 + deep * 2.1) + math.sin(x * 0.07 - deep * 1.3) > 1.15 else mix(DARK, SEA, lit)
        sway = math.sin(deep * 0.75 + t) * (0.8 + deep * (0.1 if WIDE else 0.04))
        seen = scene(round(x + sway), HORIZON - 1 - int(deep * (2.2 if WIDE else 1)))
        ripple = math.sin(x * 0.17 + deep * 2.1 + t) + math.sin(x * 0.07 - deep * 1.3 - t)
        return mix(DARK, SEA, lit) if ripple > 1.15 else mix(seen, SEA, min(0.72, 0.3 + deep * 0.018) if seen in (RED, CREAM) else 0.62)

    frame = ""
    for y in range(0, H, 2):
        last, out = None, ""
        for x in range(W):
            a, b = [(scene if v < HORIZON else water)(x, v) for v in (y, y + 1)]
            if (a, b) != last: out += "\x1b[38;2;%d;%d;%d;48;2;%d;%d;%dm" % (a + b)
            out += " " if a == b else "▀"
            last = (a, b)
        if before.get(y) != out: frame += f"\x1b[{y // 2 + 1}H{out}\x1b[0m"
        before[y] = out
    write(frame)

write("\x1b[2J\x1b[?25l")
for n in range(len(letters) + 1):
    draw(0, n, True, 0); time.sleep(0.07)
for n in range(1, 19):
    draw(round((1 - (1 - n / 18) ** 2.2), 3), len(letters), True, 0); time.sleep(0.09)
for n in range(1, 33):  # comes back to where it began
    draw(1, len(letters), n // 8 % 2 == 0, n / 32 * math.tau); time.sleep(0.1)
time.sleep(60)
