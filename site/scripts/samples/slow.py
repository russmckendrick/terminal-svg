"""An install with a lot of waiting in it, for something to cut."""
import sys, time
def say(text, wait): sys.stdout.write(text); sys.stdout.flush(); time.sleep(wait)
say("\x1b[?25l\x1b[36m●\x1b[0m Looking for the newest version\r\n", 1.6)
say("\x1b[36m●\x1b[0m Downloading\r\n", 0.4)
for i in range(25):
    say(f"\r  \x1b[33m{'█' * i}\x1b[90m{'░' * (24 - i)}\x1b[0m {i * 100 // 24:>3}%", 0.17 if i % 7 else 0.7)
say("\r\n\x1b[36m●\x1b[0m Unpacking\r\n", 2.4)
say("\x1b[36m●\x1b[0m Checking it works\r\n", 1.9)
say("\r\n\x1b[1;32m✓ Installed\x1b[0m in no time at all\r\n", 1.5)
