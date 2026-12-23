"""Tide times in the terminal: a day's curve, and where the water is now."""
import math, sys, time
W, H = 44, 11                      # the chart, in characters
def level(h): return 0.5 + 0.40 * math.sin((h - 2.4) / 12.42 * math.tau) + 0.08 * math.sin(h / 24 * math.tau)
def c(n, s): return f"\x1b[{n}m{s}\x1b[0m"
def clock(h): return f"{int(h) % 24:02}:{int(h % 1 * 60):02}"
def chart(shown, now):
    rows, at = [], int(now / 24 * W)
    for y in range(H):
        row, last = "", None
        for x in range(W):
            h = x / W * 24
            full = level(h) * H * 8 - (H - 1 - y) * 8      # eighths of this cell under water
            if x == at and shown >= 24: colour, ch = "1;31", "┃"
            elif h > shown or full < 1: colour, ch = None, " "
            else: colour, ch = ("96" if full < 9 else "36" if y < 5 else "34"), " ▁▂▃▄▅▆▇█"[min(8, int(full))]
            if colour != last: row += "\x1b[0m" + (f"\x1b[{colour}m" if colour else "")
            last = colour
            row += ch
        rows.append(row + "\x1b[0m")
    return rows
before = {}
def draw(shown, now):
    up = level(now + 0.1) > level(now)
    side = [c(1, "Harbour"), c(90, "Sat 5 Dec"), "", c("32", "▲ High ") + "05:32", c("33", "▼ Low  ") + "11:44", c("32", "▲ High ") + "17:57", c("33", "▼ Low  ") + "23:59", "",
            c("1;31", "● ") + c(1, clock(now)), f"{0.6 + level(now) * 4.4:.1f} m " + (c("32", "rising") if up else c("33", "falling")), "" ]
    out = [c(90, "╭" + "─" * (W + 2) + "┬" + "─" * 17 + "╮")]
    for a, b in zip(chart(shown, now), side):
        plain = len(__import__("re").sub(r"\x1b\[[\d;]*m", "", b))
        out.append(c(90, "│ ") + a + c(90, " │ ") + b + " " * (15 - plain) + c(90, " │"))
    out.append(c(90, "├" + "─" * (W + 2) + "┴" + "─" * 17 + "┤"))
    out.append(c(90, "│ ") + c(90, "".join(f"{h:02}:00".ljust(11) for h in (0, 6, 12, 18))) + " " * (W - 44) + "  " + " " * 16 + c(90, " │"))
    out.append(c(90, "╰" + "─" * (W + 20) + "╯"))
    for y, row in enumerate(out):
        if before.get(y) != row: sys.stdout.write(f"\x1b[{y + 1}H{row}")
        before[y] = row
    sys.stdout.flush()
sys.stdout.write("\x1b[2J\x1b[?25l")
for i in range(1, 17): draw(i * 1.5, 0); time.sleep(0.05)
for i in range(44): draw(24, 1 + i * 0.5); time.sleep(0.12)
time.sleep(0.6)
