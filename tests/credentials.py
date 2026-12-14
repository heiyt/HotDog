"""Exercise desktop credential persistence using only synthetic loopback services."""
import argparse
import json
import os
import re
import socket
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


HTTP_SERVICES = ("chat", "asr", "tts")
ALL = (*HTTP_SERVICES, "seeduplex")
UI = {s: "TEST-ONLY-UI-" + s for s in ALL}
FILE = {s: "TEST-ONLY-FILE-" + s for s in ALL}


def check_redacted(raw):
    assert not any(key.encode() in raw for key in (*UI.values(), *FILE.values())), \
        "A simulated credential was exposed in state.json or an API response"


class FakeProvider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.server.received.append((self.path, self.headers.get("Authorization")))
        response = {
            "chat": b'{"choices":[{"message":{"content":"ok"}}]}',
            "tts": b"ID3-test",
            "asr": b'{"text":"ok"}',
        }[self.path.split("/")[-1]]
        self.send_response(200)
        self.send_header("Content-Length", str(len(response)))
        self.end_headers()
        self.wfile.write(response)


@contextmanager
def running(exe, folder):
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("HOTDOG_", "XIAOWEI_")) and not k.upper().endswith("_PROXY")}
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}/"
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    command = [exe, "--no-open", "--port", str(port), "--data-dir", folder]
    with subprocess.Popen(command, env=env, stdout=subprocess.DEVNULL) as proc:
        try:
            deadline = time.monotonic() + 10
            while True:
                try:
                    with http.open(url, timeout=1) as r:
                        page = r.read()
                    check_redacted(page)
                    token = re.search(rb'name="hotdog-token" content="([^"]+)"', page)[1].decode()
                    break
                except urllib.error.URLError:
                    if proc.poll() is not None or time.monotonic() > deadline:
                        raise
                    time.sleep(.05)

            def api(route, body=None):
                wav = isinstance(body, bytes)
                req = urllib.request.Request(url + "api/" + route,
                    data=body if wav else json.dumps(body or {}).encode(),
                    headers={"X-HotDog": token, "Content-Type": "audio/wav" if wav else "application/json"})
                with http.open(req, timeout=6) as response:
                    raw = response.read()
                check_redacted(raw)
                state_file = folder / "state.json"
                if state_file.exists():
                    check_redacted(state_file.read_bytes())
                return raw if route == "tts" else json.loads(raw)

            yield api
            api("exit")
            assert proc.wait(timeout=5) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


def services(mock, keys, path="original"):
    base = f"http://127.0.0.1:{mock.server_port}/{path}/"
    entries = {s: dict(url=base+s, model="mock", voice="test", key=keys.get(s, ""))
               for s in HTTP_SERVICES}
    entries["seeduplex"] = {"key": keys.get("seeduplex", "")}
    return entries


def check_flags(state, present):
    assert state["voice"]["startVoice"] is False
    assert not state.get("keyError")
    for service in ALL:
        assert state["keyed"][service] == (service in present), service


def save(api, mock, keys, present, path="original", remove=()):
    state = api("settings", dict(name="热狗", persona="离线测试", voice={"startVoice": False},
        services=services(mock, keys, path), removeKeys={s: True for s in remove}))
    check_flags(state, present)


def probe(api, mock, keys, path="original"):
    # Seeduplex has a fixed cloud address. Only inspect its saved-key flag.
    state = api("state")
    check_flags(state, keys)
    expected = services(mock, {}, path)
    for service in HTTP_SERVICES:
        assert state["services"][service]["url"] == expected[service]["url"]
    mock.received.clear()
    assert api("test-chat", {"services": expected})["reply"] == "ok"
    assert api("asr", Path(__file__).with_name("voice-fixture.wav").read_bytes())["text"] == "ok"
    assert api("tts", {"text": "test"}) == b"ID3-test"
    assert mock.received == [(f"/{path}/{s}", "Bearer " + keys[s] if s in keys else None)
                             for s in HTTP_SERVICES], "Unexpected credential or URL"


def run(exe, mock, folder):
    with running(exe, folder) as api:
        check_flags(api("state"), ())
        save(api, mock, UI, ALL)
    with running(exe, folder) as api:
        probe(api, mock, UI)
        save(api, mock, {}, ALL)
        probe(api, mock, UI)
        save(api, mock, {}, ["seeduplex"], "changed")
    with running(exe, folder) as api:
        probe(api, mock, {"seeduplex": UI["seeduplex"]}, "changed")
        save(api, mock, UI, ALL)
        save(api, mock, {}, (), remove=ALL)
    with running(exe, folder) as api:
        probe(api, mock, {})
    print("PASS: four credentials, restart, blank reuse, URL change, removal, redaction")

    profile = folder / "preset"
    profile.mkdir()
    preset = profile / "providers.json"
    original = json.dumps(services(mock, FILE), indent=2).encode("utf-8-sig")
    preset.write_bytes(original)
    with running(exe, profile) as api:
        probe(api, mock, FILE)
        save(api, mock, UI, ALL)
    with running(exe, profile) as api:
        probe(api, mock, UI)
        save(api, mock, {}, (), remove=ALL)
    with running(exe, profile) as api:
        probe(api, mock, {})
    assert preset.read_bytes() == original, "providers.json was modified"
    print("PASS: existing preset, UI override, persistent removal, original file intact")

    damaged = folder / "unreadable"
    with running(exe, damaged) as api:
        save(api, mock, UI, ALL)
    path = damaged / "state.json"
    disk = json.loads(path.read_bytes())
    disk["sealed_keys"][-1] ^= 1
    path.write_text(json.dumps(disk), encoding="utf-8")
    with running(exe, damaged) as api:
        state = api("state")
        assert state["keyError"] and not any(state["keyed"].values())
        api("remember", {"text": "保留记忆"})
        api("settings", state)
        for keys in ({}, UI):
            state["services"] = services(mock, keys, "new")
            try:
                api("settings", state)
            except urllib.error.HTTPError as error:
                assert error.code == 400
                check_redacted(error.read())
            else:
                raise AssertionError("Overwrote unreadable keys without confirmation")
            assert json.loads(path.read_bytes())["sealed_keys"] == disk["sealed_keys"]
        state["replaceUnreadableKeys"] = True
        api("settings", state)
    with running(exe, damaged) as api:
        probe(api, mock, UI, "new")
        assert api("state")["memories"] == ["保留记忆"]
    print("PASS: unreadable vault preserved until confirmed replacement, memory intact")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    executable = parser.parse_args().exe.resolve(strict=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), FakeProvider) as server:
        server.received = []
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            with tempfile.TemporaryDirectory(prefix="hotdog-keys-") as directory:
                run(executable, server, Path(directory))
        finally:
            server.shutdown()
            worker.join()
