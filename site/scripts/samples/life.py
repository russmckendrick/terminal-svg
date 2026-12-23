"""Conway's Life, in half blocks: a glider gun."""
import sys, time
W, H = 64, 34
GUN = """........................O...........
......................O.O...........
............OO......OO............OO
...........O...O....OO............OO
OO........O.....O...OO..............
OO........O...O.OO....O.O...........
..........O.....O.......O...........
...........O...O....................
............OO......................"""
live = {(x + 3, y + 3) for y, r in enumerate(GUN.splitlines()) for x, ch in enumerate(r) if ch == "O"}
def step(live):
    near = {}
    for x, y in live:
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                if dx or dy: near[x + dx, y + dy] = near.get((x + dx, y + dy), 0) + 1
    return {p for p, n in near.items() if (n == 3 or (n == 2 and p in live)) and -4 < p[0] < W + 4 and -4 < p[1] < H + 4}
for _ in range(90): live = step(live)
sys.stdout.write("\x1b[2J\x1b[?25l")
before = {}
for _ in range(60):                # the gun repeats every 30
    frame = ""
    for y in range(0, H, 2):
        last, out = None, ""
        for x in range(W):
            a, b = (x, y) in live, (x, y + 1) in live
            colour = 33 if y < 12 else 32 if y < 22 else 36
            if a or b:
                if colour != last: out += f"\x1b[1;{colour}m"; last = colour
                out += "█" if a and b else "▀" if a else "▄"
            else: out += " "
        if before.get(y) != out: frame += f"\x1b[{y // 2 + 1}H{out}\x1b[0m"
        before[y] = out
    sys.stdout.write(frame); sys.stdout.flush(); time.sleep(0.1); live = step(live)
