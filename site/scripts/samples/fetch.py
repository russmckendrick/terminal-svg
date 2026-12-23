"""Several downloads at once, each with its own bar."""
import sys, time
FILES = [("dover", 34, 1.0), ("leith", 52, 0.7), ("liverpool", 28, 1.5), ("newlyn", 45, 0.85), ("aberdeen", 39, 1.25), ("holyhead", 61, 0.62), ("lerwick", 25, 1.8), ("portsmouth", 48, 0.95)]
RAMP = [(233, 86, 120), (240, 120, 96), (246, 168, 90), (238, 208, 110), (170, 210, 130), (100, 200, 160)]
W, SPIN = 34, "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
sys.stdout.write("\x1b[?25l\x1b[1mFetching tide tables\x1b[0m\r\n\r\n" + "\r\n" * len(FILES))
for f in range(62):
    out, done = f"\x1b[{len(FILES)}A", 0
    for name, size, speed in FILES:
        p = min(1, f / 60 * speed * 1.62)
        done += p >= 1
        n, bar = int(p * W), ""
        for i in range(n):
            if i % 6 == 0: bar += "\x1b[38;2;%d;%d;%dm" % RAMP[min(5, i // 6)]
            bar += "━"
        mark = "\x1b[32m✓\x1b[0m" if p >= 1 else f"\x1b[36m{SPIN[f % 10]}\x1b[0m"
        out += f"\r{mark} {name:<11}{bar}\x1b[90m{'─' * (W - n)}\x1b[0m {int(p * size):>3} MB\x1b[K\r\n"
    sys.stdout.write(out); sys.stdout.flush(); time.sleep(0.09)
sys.stdout.write("\r\n\x1b[1;32m8 ports, ready for the year\x1b[0m\r\n"); time.sleep(1.2)
