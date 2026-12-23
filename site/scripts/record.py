#!/usr/bin/env python3
"""Make the site's recordings again, by asking terminal-svg's MCP server.

    python3 site/scripts/record.py path/to/terminal-svg [log|samples|sunrise|vim|secret ...]

With no names it does all of them, in about a minute.

Every command is really run, in a throwaway folder with a plain zsh and a
starship prompt, so nothing of yours is in the picture. Writes the casts to
site/recordings/ and the calls that made them to site/src/data/made.json.
Then run scripts/render.sh to draw the pictures.
"""
import json, pathlib, shutil, subprocess, sys, tempfile, time

SITE = pathlib.Path(__file__).resolve().parent.parent
BIN = str(pathlib.Path(sys.argv[1]).resolve())
WANT = set(sys.argv[2:]) or {"log", "samples", "sunrise", "vim", "secret"}
KEEP = SITE / "recordings"
OUT = SITE / "src/assets/out"

work = pathlib.Path(tempfile.mkdtemp(prefix="tsvg-"))
home, project, library = work / "home", work / "harbour", work / "library"
for d in (home, project, library):
    d.mkdir()
(work / "bin").mkdir()
(work / "bin" / "terminal-svg").symlink_to(BIN)

(home / ".zshrc").write_text(
    'PS1="%F{red}❯%f "\nunsetopt PROMPT_SP\nexport CLICOLOR=1 LSCOLORS=exgxcxdxcxegedabagacad\n'
    "alias ls='ls -G'\n"
)
env = {
    "HOME": str(home), "ZDOTDIR": str(home), "SHELL": "/bin/zsh", "LANG": "en_GB.UTF-8",
    "PATH": f"{work}/bin:/usr/bin:/bin:/usr/sbin:/sbin", "TERM": "xterm-256color",
    "GIT_CONFIG_NOSYSTEM": "1", "GIT_PAGER": "cat", "PAGER": "cat", "SHELL_SESSIONS_DISABLE": "1",
}


def git(*args, when="2026-12-01T10:00:00Z"):
    subprocess.run(["git", *args], cwd=project, check=True, capture_output=True, env={
        **env, "GIT_AUTHOR_DATE": when, "GIT_COMMITTER_DATE": when,
        "GIT_AUTHOR_NAME": "Sam", "GIT_AUTHOR_EMAIL": "sam@example.com",
        "GIT_COMMITTER_NAME": "Sam", "GIT_COMMITTER_EMAIL": "sam@example.com"})


# A small project with a branch in it, for something to look at.
git("init", "-b", "main")
git("config", "user.name", "Sam"); git("config", "user.email", "sam@example.com")
def commit(name, text, message, when):
    (project / name).write_text(text); git("add", "-A"); git("commit", "-m", message, when=when)
commit("README.md", "# Harbour\n\nTide times in the terminal.\n", "Start with a README", "2026-12-01T10:00:00Z")
commit("tides.py", "print('High water 14:32')\n", "Print the next high water", "2026-12-02T10:00:00Z")
git("checkout", "-b", "colour")
commit("tides.py", "print('\\033[36mHigh water\\033[0m 14:32')\n", "Colour the output", "2026-12-03T10:00:00Z")
commit("tides.py", "print('\\033[36mHigh water\\033[0m 14:32')\nprint('\\033[34mLow water\\033[0m  20:47')\n", "Show low water too", "2026-12-04T10:00:00Z")
git("checkout", "main")
commit("LICENSE", "MIT\n", "Add the licence", "2026-12-04T12:00:00Z")
git("merge", "--no-ff", "colour", "-m", "Merge branch 'colour'", when="2026-12-05T10:00:00Z")
git("tag", "v0.1.0")

server = subprocess.Popen([BIN, "mcp", "--library", str(library)], cwd=project, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE)
count = 0


def ask(method, params, notify=False):
    global count
    message = {"jsonrpc": "2.0", "method": method, "params": params}
    if not notify:
        count += 1
        message["id"] = count
    server.stdin.write(json.dumps(message) + "\n"); server.stdin.flush()
    while not notify:
        reply = json.loads(server.stdout.readline())
        if reply.get("id") == count:
            if "error" in reply: sys.exit(f"{method}: {reply['error']}")
            return reply["result"]


ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "site", "version": "1"}})
ask("notifications/initialized", {}, notify=True)


def tool(name, /, **args):
    result = ask("tools/call", {"name": name, "arguments": args})
    text = "\n".join(c["text"] for c in result["content"] if c["type"] == "text")
    if result.get("isError"): sys.exit(f"{name}: {text}")
    return text


def session_in(text):
    return next(line.split()[-1] for line in text.splitlines() if line.startswith("session:"))


def record(name, cols, rows, *typed):
    session = session_in(tool("record_start", name=name, cols=cols, rows=rows, cwd=str(project)))
    for text in typed:
        tool("record_input", session=session, text=text, keys=["Enter"])
    print(tool("record_stop", session=session).splitlines()[0])
    shutil.copy(library / f"{name}.cast", KEEP / f"{name}.cast")


if "log" in WANT:
    record("log", 72, 17,
        "git log --oneline --graph --color",
        "git log --oneline --graph --color | terminal-svg -o log.svg",
        "du -h log.svg")
    # An SVG keeps the options it was drawn with, so give it a path with no name in it
    shutil.copy(SITE / "scripts/look/ink.toml", project)
    tool("render", recording="log", output=str(OUT / "log.svg"), overwrite=True,
         style={"theme": "./ink.toml", "no_shadow": True, "title": ""})
    # What the front page's "in front of any command" tabs show, by running them
    def run(line, made_file, out):
        subprocess.run(["/bin/zsh", "-c", line], cwd=project, check=True, env=env)
        shutil.copy(project / made_file, OUT / out)
    run("terminal-svg -o log.svg -- git log --oneline --graph --color", "log.svg", "run.svg")
    run("git diff --color v0.1.0~1 | terminal-svg -o diff.svg", "diff.svg", "pipe.svg")
    subprocess.run([BIN, "-t", "./ink.toml", "--no-shadow", "--title", "", "-o", "404.svg", "--", "ls", "this-page"], cwd=project, env=env)
    shutil.copy(project / "404.svg", OUT / "404.svg")

if "samples" in WANT:
    # The programs in samples/, all at once, each on its own in a terminal its size
    shutil.copytree(SITE / "scripts/samples", project, dirs_exist_ok=True)
    sizes = {"sea": (64, 17), "tides": (66, 15), "fetch": (58, 12), "slow": (46, 10)}
    opened = {}
    for name, (cols, rows) in sizes.items():
        out = tool("record_start", name=name, cols=cols, rows=rows, cwd=str(project), command=f"python3 {name}.py")
        opened[name] = session_in(out)
    time.sleep(16)
    for name, session in opened.items():
        print(tool("record_stop", session=session).splitlines()[0])
        shutil.copy(library / f"{name}.cast", KEEP / f"{name}.cast")
    # The same install without the waiting: what the front page races it against
    subprocess.run([BIN, "edit", KEEP / "slow.cast", "--max-pause", "0.5", "--cut", "3.5-7", "-o", KEEP / "slow-cut.cast"], check=True)

if "sunrise" in WANT:
    # The top of the front page: somebody runs a program, which draws the headline.
    # One the shape of a desktop, one the shape of a phone.
    shutil.copy(SITE / "scripts/samples/sunrise.py", project)
    for name, (cols, rows) in {"sunrise": (112, 30), "sunrise-tall": (72, 76)}.items():
        session = session_in(tool("record_start", name=name, cols=cols, rows=rows, cwd=str(project)))
        # Type it in the middle, clear of the page's header. The page starts there
        middle = f"unsetopt PROMPT_CR; printf '\\e[2J\\e[{rows // 2 - 2};{cols // 2 - 10}H'"
        tool("record_input", session=session, text=middle, keys=["Enter"])
        time.sleep(0.6)
        began = time.time()
        tool("record_input", session=session, text="python3 sunrise.py", keys=["Enter"], timeout_seconds=9)
        time.sleep(max(0, 9 - (time.time() - began)))  # it draws for about eight seconds
        print(tool("record_stop", session=session).splitlines()[0])
        shutil.copy(library / f"{name}.cast", KEEP / f"{name}.cast")

if "vim" in WANT:
    # Somebody writing a little Python in vim, then running it
    (home / ".vimrc").write_text(
        "syntax on\nset nocompatible autoindent expandtab shiftwidth=4 number noshowcmd noruler laststatus=2 shortmess+=I t_ti= t_te=\n"
        "hi LineNr ctermfg=8\nhi StatusLine cterm=NONE ctermfg=0 ctermbg=4\nset statusline=\\ %f\\ %m\nset background=dark\n")
    (project / "hello.py").unlink(missing_ok=True)
    calls = [["record_start", {"name": "vim", "cols": 60, "rows": 15}]]
    out = tool("record_start", name="vim", cols=60, rows=15, cwd=str(project))
    began = time.time()
    for text, keys in [
        ("vim hello.py", ["Enter"]), ("i", []),
        ("# Say something kind", ["Enter"]), ("names = ['Ada', 'Grace', 'Linus']", ["Enter", "Enter"]),
        ("for n, name in enumerate(names):", ["Enter"]), ("    print(f'\\033[3{n + 4}mHello, {name}!\\033[0m')", ["Escape"]),
        (":wq", ["Enter"]), ("python3 hello.py", ["Enter"]),
    ]:
        # When each call was made, so the page can keep time with the recording
        calls.append(["record_input", {"text": text, "keys": keys, "at": round(time.time() - began, 2)}])
        tool("record_input", session=session_in(out), text=text, keys=keys)
    calls.append(["record_stop", {"at": round(time.time() - began, 2)}])
    print(tool("record_stop", session=session_in(out)).splitlines()[0])
    shutil.copy(SITE / "scripts/look/ink.toml", project)
    tool("render", recording="vim", output=str(OUT / "vim.svg"), overwrite=True,
         style={"theme": "./ink.toml", "no_shadow": True, "title": "", "speed": 1.5})
    calls.append(["render", {}])
    (SITE / "src/data/made.json").write_text(json.dumps(calls, indent=2, ensure_ascii=False) + "\n")
    shutil.copy(library / "vim.cast", KEEP / "vim.cast")

if "secret" in WANT:
    # Amazon's own example key, and a made-up password.
    (project / ".env").write_text("REGION=eu-west-2\nAWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE\nDATABASE_URL=postgres://tides:low-water-7@db.example.com/harbour\n")
    record("secret", 72, 7, "cat .env")
    found = tool("edit", recording="secret", redact_secrets=True, name="secret-masked")
    print(found)
    shutil.copy(library / "secret-masked.cast", KEEP / "secret-masked.cast")

server.stdin.close(); server.wait(10)
shutil.rmtree(work)
