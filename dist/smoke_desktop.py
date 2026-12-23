#!/usr/bin/env python3
"""Tries an installed desktop app, with a temporary `YAI_HOME`.

usage: smoke_desktop.py APP_EXECUTABLE

The server beside it must answer on its own and end with its pipe; the app must
start it and, killed, leave nothing behind. Only processes started here are
ended.
"""

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

WAIT = 60
# Never through a proxy: this is the loopback.
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def until(what, check):
    end = time.monotonic() + WAIT
    while time.monotonic() < end:
        found = check()
        if found:
            return found
        time.sleep(0.2)
    raise SystemExit(f"smoke: timed out waiting for {what}")


def health(url, token):
    request = urllib.request.Request(f"{url}/api/health", headers={"Authorization": f"Bearer {token}"})
    try:
        with HTTP.open(request, timeout=5) as answer:
            return answer.read().decode()
    except (urllib.error.URLError, OSError):
        return None


def tokens(home):
    return list((home / "server-auth").glob("*.token"))


def main(app):
    app = pathlib.Path(app).resolve()
    suffix = ".exe" if os.name == "nt" else ""
    server = app.with_name(f"yai-server{suffix}")
    for file in (app, server):
        if not file.is_file():
            raise SystemExit(f"smoke: {file} is missing")
    # Under the user's profile: Windows refuses a token anywhere else.
    home = pathlib.Path(tempfile.mkdtemp(prefix=".yai-smoke-", dir=pathlib.Path.home()))
    env = {**os.environ, "YAI_HOME": str(home)}
    started = []
    try:
        # The guard that keeps `llama-server` from outliving the server.
        echo = ["cmd", "/c", "echo", "guarded"] if os.name == "nt" else ["/bin/echo", "guarded"]
        said = subprocess.run(
            [server, "__guard", *echo], env=env, stdin=subprocess.PIPE, capture_output=True, timeout=WAIT
        )
        if said.returncode != 0:
            raise SystemExit(f"smoke: the guard failed: {said}")

        alone = subprocess.Popen(
            [server, "--parent-pipe"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )
        started.append(alone)
        url = alone.stdout.readline().decode().strip()
        token = until("the token", lambda: tokens(home))[0].read_text().strip()
        print("smoke: the server answers:", until("its health", lambda: health(url, token)))
        alone.stdin.close()
        alone.wait(timeout=WAIT)
        until("the token to go", lambda: not tokens(home))

        window = subprocess.Popen([app], env=env)
        started.append(window)
        file = until("the app to start its server", lambda: tokens(home))[0]
        url, token = f"http://127.0.0.1:{file.stem}", file.read_text().strip()
        until("that server's health", lambda: health(url, token))
        time.sleep(3)
        if window.poll() is not None:
            raise SystemExit(f"smoke: the app left by itself ({window.returncode})")
        # The hardest way out: the server only has its pipe closing to go by.
        window.kill()
        window.wait(timeout=WAIT)
        until("the app's server to end", lambda: not health(url, token))
        print("smoke: the app started its server and nothing was left behind")
    finally:
        for process in started:
            if process.poll() is None:
                process.kill()
                process.wait()
        shutil.rmtree(home, ignore_errors=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
