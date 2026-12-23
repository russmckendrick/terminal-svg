#!/usr/bin/env python3
"""Take the pictures of the Mac app used in the docs and on the website.

    python3 scripts/app-screenshots.py              every scene, into docs/assets/app
    python3 scripts/app-screenshots.py assistant    one scene, or several

Builds the app with its driver, fills a library under target/ with made-up
recordings, and works the real app through each scene: nothing of yours is
opened, and no window needs the screen. Google Chrome then puts each picture in
a Mac window, with the corners, buttons and shadow the driver leaves out.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs/assets/app"
WORK = ROOT / "target/screenshots"
BIN = ROOT / "target/opt/debug/terminal-svg"
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
WIDTH, HEIGHT, MARGIN = 1180, 780, 56

G, C, Y, M, D, B, R = (f"\x1b[{n}m" for n in ("32", "36", "33", "35", "90", "1", "0"))


def session(path, title, steps, by_ai=False):
    """A recording: each step is a command and the lines it prints."""
    t, events = 0.2, []

    def out(delay, text):
        nonlocal t
        t = round(t + delay, 3)
        events.append([t, "o", text])

    prompt = f"{B}{G}➜{R} {C}~/shop{R} "
    out(0, prompt)
    for command, lines in steps:
        for i, key in enumerate(command):
            out(0.5 if i == 0 else 0.06 + (i * 7 % 5) / 60, key)
        out(0.3, "\r\n")
        for wait, line in lines:
            out(wait, line + "\r\n")
        out(0.2, prompt)
    header = {"version": 2, "width": 74, "height": 18, "title": title}
    if by_ai:
        header["env"] = {"TERMINAL_SVG_SOURCE": "mcp"}
    path.write_text("\n".join(json.dumps(x) for x in [header, *events]) + "\n")


def fill(library):
    tests = [(0.12, f"  {G}✓{R} {name} {D}{ms} ms{R}") for name, ms in [
        ("adds an item to the basket", 12), ("applies a discount code", 8),
        ("rejects an expired card", 21), ("sends the receipt", 34),
        ("restocks a returned item", 15)]]
    session(library / "run the tests.cast", "npm test", [
        ("npm test", [(0.6, ""), (0.1, f"{B}checkout{R}"), *tests, (0.3, ""),
                      (0.1, f"{G}5 passing{R} {D}(90 ms){R}")])], by_ai=True)
    session(library / "install steps.cast", "install steps", [
        ("git clone https://example.com/shop.git", [
            (0.5, "Cloning into 'shop'..."), (0.9, "Receiving objects: 100% (1204/1204), done.")]),
        ("cd shop && npm install", [
            (1.6, ""), (0.1, f"added {B}312{R} packages in 4s"), (0.1, f"{G}found 0 vulnerabilities{R}")]),
        ("npm run dev", [
            (0.7, ""), (0.1, f"  {G}{B}ready{R} in 412 ms"), (0.1, ""),
            (0.1, f"  {G}➜{R}  Local: {C}http://localhost:5173/{R}")])], by_ai=True)
    session(library / "git log.cast", "git log", [
        ("git log --oneline --graph", [(0.05, f"* {Y}{sha}{R} {text}") for sha, text in [
            ("8f3c1a2", f"({C}main{R}) Show stock levels on the product page"),
            ("51d9e07", "Fix rounding in the basket total"),
            ("c02b6f4", "Send receipts in the shopper's language"),
            ("9ae4413", "Move the checkout to its own route"),
            ("2b7705d", "Add discount codes")]])])
    for i, name in enumerate(["git log", "run the tests", "install steps"]):
        when = time.time() - 9000 + i * 2400
        os.utime(library / f"{name}.cast", (when, when))
    shutil.copy(ROOT / "docs/assets/demo.cast", library / "deploy.cast")


def fresh(name):
    folder = WORK / name
    (folder / "data").mkdir(parents=True)
    (folder / "library").mkdir()
    (folder / "home").mkdir()
    (folder / "config.toml").write_text("")
    return folder


def environment(folder, **more):
    return {
        "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": str(folder / "home"), "SHELL": "/bin/sh",
        "PS1": "$ ", "LC_CTYPE": "UTF-8", "BASH_SILENCE_DEPRECATION_WARNING": "1", **more,
    }


def shoot(name, commands, *, dark=False, files=True, before=None):
    folder = fresh(name)
    if files:
        fill(folder / "library")
    (folder / "data/settings.json").write_text(json.dumps({"appearance": "dark" if dark else "light"}))
    helper = before(folder) if before else None
    picture = folder / "raw.png"
    script = "\n".join(["wait 1600", *commands, f"screenshot {picture}", "quit", ""])
    ran = subprocess.run(
        [BIN, "--config", folder / "config.toml", "app", "--library", folder / "library", "--data", folder / "data"],
        input=script, text=True, capture_output=True, timeout=60, cwd=folder,
        env=environment(folder, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE=f"{WIDTH}x{HEIGHT}"),
    )
    if helper:
        helper()
    failed = [line for line in ran.stdout.splitlines() if '"ok":false' in line]
    if failed or not picture.exists():
        sys.exit(f"{name}: {failed or ran.stderr}")
    window(folder, picture, OUT / f"{name}.png", dark)


def window(folder, picture, to, dark):
    lights = "".join(
        f'<i style="left:{x - 7}px;background:{c}"></i>' for x, c in [(23, "#ff5f57"), (46, "#febc2e"), (69, "#28c840")])
    edge = "rgba(255,255,255,.18)" if dark else "rgba(0,0,0,.12)"
    page = folder / "window.html"
    page.write_text(f"""<!doctype html><meta charset="utf-8"><style>
      html,body{{margin:0;background:transparent}}
      div{{position:absolute;left:{MARGIN}px;top:{MARGIN - 16}px;width:{WIDTH}px;height:{HEIGHT}px;
        border-radius:16px;overflow:hidden;background:url({picture.name}) 0 0/100% 100%;
        box-shadow:0 0 0 .5px {edge},0 18px 44px rgba(0,0,0,.28)}}
      i{{position:absolute;top:17px;width:14px;height:14px;border-radius:50%}}
    </style><div>{lights}</div>""")
    subprocess.run(
        [CHROME, "--headless", f"--user-data-dir={folder / 'chrome'}", "--hide-scrollbars",
         "--allow-file-access-from-files", "--force-device-scale-factor=2", "--default-background-color=00000000",
         f"--window-size={WIDTH + 2 * MARGIN},{HEIGHT + 2 * MARGIN}", f"--screenshot={to}", page.as_uri()],
        check=True, capture_output=True, timeout=60)
    print(to)


def assistant(folder):
    """Stands in for an AI assistant: records over MCP while the app watches."""
    # Its own prompt: the usual one names the Mac and whoever is using it.
    (folder / "home/.profile").write_text(
        "PS1='\\[\\e[1;32m\\]➜ \\[\\e[0;36m\\]\\W\\[\\e[0m\\] '\n")
    (folder / "home/app").mkdir()
    server = subprocess.Popen(
        [BIN, "mcp", "--library", folder / "library"], cwd=folder / "home/app", env=environment(folder),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    asked = 0

    def send(method, params, reply=True):
        nonlocal asked
        asked += 1
        message = {"jsonrpc": "2.0", "method": method, "params": params}
        server.stdin.write(json.dumps(message | ({"id": asked} if reply else {})) + "\n")
        server.stdin.flush()
        return json.loads(server.stdout.readline()) if reply else None

    def tool(name, /, **arguments):
        return send("tools/call", {"name": name, "arguments": arguments})["result"]["content"][0]["text"]

    send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "screenshots", "version": "1"}})
    send("notifications/initialized", {}, reply=False)
    key = re.search(r"session: (\S+)", tool("record_start", name="set up the project")).group(1)
    tool("record_input", session=key, text="mkdir -p src docs", keys=["Enter"])
    tool("record_input", session=key, text="echo '# Shop' > README.md && ls -p", keys=["Enter"], wait_for="src/")

    def stop():
        tool("record_stop", session=key)
        server.stdin.close()
        server.wait(10)

    return stop


SCENES = {
    "library": (["key escape"], {}),
    "editor": (["click 150 220", "wait 900", "key space", "click 640 740", "wait 500"], {}),
    "timeline": (["click 150 220", "wait 900", "key space", "click label:Events", "wait 300", "drag 480 705 to 700 705",
                  "wait 500"], {}),
    "export": (["click 150 220", "wait 900", "key space", "click 640 740", "click label:Export…", "wait 2500",
                "click 459 353", "wait 800"], {}),
    "recording": (["click 300 89", "type vim -u NONE -c 'syntax on' notes.md", "key enter", "wait 1200", "type i",
                   "type # Release notes", "key enter", "key enter", "type - Record from the app", "key enter",
                   "type - Watch an assistant record", "wait 600"], {}),
    "assistant": (["click 150 220", "wait 1200"], {"before": assistant}),
}
SCENES |= {f"{name}-dark": (steps, options | {"dark": True}) for name, (steps, options) in SCENES.items()}

if __name__ == "__main__":
    wanted = sys.argv[1:] or list(SCENES)
    if unknown := set(wanted) - set(SCENES):
        sys.exit(f"no scene called {', '.join(unknown)}; there are {', '.join(SCENES)}")
    subprocess.run(
        ["cargo", "build", "--quiet", "--features", "app-driver", "--target-dir", "target/opt"], cwd=ROOT, check=True,
        env=os.environ | {"CARGO_PROFILE_DEV_OPT_LEVEL": "3", "CARGO_PROFILE_DEV_DEBUG": "0"})
    if WORK.exists():
        shutil.rmtree(WORK)
    OUT.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(3) as pool:
        for shot in [pool.submit(shoot, name, SCENES[name][0], **SCENES[name][1]) for name in wanted]:
            shot.result()
