#!/usr/bin/env python3
"""Make the site's recordings again, by asking terminal-svg's MCP server.

    python3 site/scripts/record.py path/to/terminal-svg

Every command is really run, in a throwaway folder with a plain zsh and a
starship prompt, so nothing of yours is in the picture. Writes the casts to
site/recordings/ and the calls that made them to site/src/data/made.json.
Then run scripts/render.sh to draw the pictures.
"""
import json, os, pathlib, shutil, subprocess, sys, tempfile

SITE = pathlib.Path(__file__).resolve().parent.parent
BIN = str(pathlib.Path(sys.argv[1]).resolve())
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


def record(name, cols, rows, *typed, wait=None):
    calls = [["record_start", {"name": name, "cols": cols, "rows": rows}]]
    out = tool("record_start", name=name, cols=cols, rows=rows, cwd=str(project))
    print(out)
    session = next(w.strip("`\".,") for l in out.splitlines() if "ession" in l for w in l.split() if any(c.isdigit() for c in w))
    for text in typed:
        shown = tool("record_input", session=session, text=text, keys=["Enter"])
        calls.append(["record_input", {"text": text, "keys": ["Enter"]}])
        print(shown)
    print(tool("record_stop", session=session))
    calls.append(["record_stop", {}])
    shutil.copy(library / f"{name}.cast", KEEP / f"{name}.cast")
    return calls


made = {}
made["log"] = record("log", 72, 17,
    "git log --oneline --graph --color",
    "git log --oneline --graph --color | terminal-svg -o log.svg",
    "du -h log.svg")
# An SVG keeps the options it was drawn with, so give it a path with no name in it
shutil.copy(SITE / "scripts/look/ink.toml", project)
tool("render", recording="log", output=str(OUT / "log.svg"), overwrite=True,
     style={"theme": "./ink.toml", "no_shadow": True, "title": ""})
made["log"].append(["render", {}])
# What the front page's "in front of any command" tabs show, by running them
def run(line, made_file, out):
    subprocess.run(["/bin/zsh", "-c", line], cwd=project, check=True, env=env)
    shutil.copy(project / made_file, OUT / out)
run("terminal-svg -o log.svg -- git log --oneline --graph --color", "log.svg", "run.svg")
run("git diff --color v0.1.0~1 | terminal-svg -o diff.svg", "diff.svg", "pipe.svg")
subprocess.run([BIN, "-t", "./ink.toml", "--no-shadow", "--title", "", "-o", "404.svg", "--", "ls", "this-page"], cwd=project, env=env)
shutil.copy(project / "404.svg", OUT / "404.svg")
# Amazon's own example key, and a made-up password.
(project / ".env").write_text("REGION=eu-west-2\nAWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE\nDATABASE_URL=postgres://tides:low-water-7@db.example.com/harbour\n")
made["secret"] = record("secret", 72, 7, "cat .env")
found = tool("edit", recording="secret", redact_secrets=True, name="secret-masked")
print(found)
shutil.copy(library / "secret-masked.cast", KEEP / "secret-masked.cast")
(SITE / "src/data/made.json").write_text(json.dumps(made, indent=2, ensure_ascii=False) + "\n")
server.stdin.close(); server.wait(10)
shutil.rmtree(work)
