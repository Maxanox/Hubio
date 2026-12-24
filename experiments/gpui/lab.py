#!/usr/bin/env python3
"""Runs the pieces in Hubio's compositor, on a hidden screen, with a real core.

Used by the measurements and the screenshots of README.md. Needs Xvfb,
xdotool, ImageMagick, and the binaries (see README.md, "Try it").
"""

import json, os, shutil, signal, socket, subprocess, tempfile, threading, time
from pathlib import Path

LAB = Path(__file__).resolve().parent
ROOT = LAB.parent.parent
GPUI = LAB / "target/release/hubio-gpui-lab"
BIN = Path(os.environ.get("HUBIO_BIN", ROOT / "target/release"))
COMPOSITOR = Path(os.environ.get("HUBIO_COMPOSITOR_BIN", BIN / "hubio-compositor"))
TIMER = "org.atelier.focus-timer"


def descendants(pid):
    """pid and every process under it."""
    children = {}
    for stat in Path("/proc").glob("[0-9]*/stat"):
        try:
            fields = stat.read_text().rsplit(")", 1)[1].split()
        except OSError:
            continue
        children.setdefault(int(fields[1]), []).append(int(stat.parent.name))
    found, todo = [], [pid]
    while todo:
        p = todo.pop()
        found.append(p)
        todo += children.get(p, [])
    return found


def pss(pid):
    """Memory of a program and its children, in MB, shared pages split."""
    total = 0
    for p in descendants(pid):
        try:
            for line in Path(f"/proc/{p}/smaps_rollup").read_text().splitlines():
                if line.startswith("Pss:"):
                    total += int(line.split()[1])
        except OSError:
            pass
    return total / 1024


def cpu(pid):
    """Processor time used so far, in seconds."""
    total = 0
    for p in descendants(pid):
        try:
            fields = Path(f"/proc/{p}/stat").read_text().rsplit(")", 1)[1].split()
            total += int(fields[11]) + int(fields[12])
        except OSError:
            pass
    return total / os.sysconf("SC_CLK_TCK")


def now_us():
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1000


class Lab:
    def __init__(self, compositor_args=(), command=("sleep", "1000"), display=":77", env=(), core=True):
        self.dir = Path(tempfile.mkdtemp(prefix="hubio-lab-"))
        self.display = display
        self.procs = []
        self.commits = self.dir / "commits"
        self.sock = self.dir / "hubio.sock"
        run = self.dir / "run"
        run.mkdir(mode=0o700)
        apps = self.dir / "apps"
        apps.mkdir()
        shutil.copytree(ROOT / "examples/store" / TIMER, apps / TIMER)
        for name in ("home", "agents", "services"):
            (self.dir / name).mkdir()
        self.env = dict(
            os.environ,
            DISPLAY=display,
            XDG_RUNTIME_DIR=str(run),
            HUBIO_SOCKET=str(self.sock),
            HUBIO_COMMIT_LOG=str(self.commits),
            LIBGL_ALWAYS_SOFTWARE="1",
            **dict(env),
        )
        self.env.pop("WAYLAND_DISPLAY", None)
        self.start("xvfb", ["Xvfb", display, "-screen", "0", "1280x800x24", "-nolisten", "tcp"])
        if core:
            self.start("core", [BIN / "hubiod", "--socket", self.sock, "--components", ROOT / "components",
                                "--user-agents", self.dir / "agents", "--user-apps", apps,
                                "--user-services", self.dir / "services", "--audit", self.dir / "audit.jsonl",
                                "--state", self.dir / "state", "--home", self.dir / "home",
                                "--identity", "declared"])
            self.wait(self.sock.exists, "the core")
            self.core("approve_app", id=TIMER)
        self.compositor = self.start(
            "compositor", [COMPOSITOR, "--backend", "winit", *compositor_args, "--", *command])
        self.wait(lambda: list(run.glob("hubio-compositor-*.sock")), "the compositor")
        self.control_sock = next(run.glob("hubio-compositor-*.sock"))
        self.wayland = self.control_sock.name.removeprefix("hubio-compositor-").removesuffix(".sock")
        # winit opens the window where it wants: fill the screen.
        self.wait(lambda: self.x("search", "--name", "^Hubio$", check=False), "the window")
        window = self.x("search", "--name", "^Hubio$").split()[0]
        self.x("windowmove", window, "0", "0")
        self.x("windowsize", window, "1280", "800")
        self.x("windowfocus", window, check=False)

    def start(self, name, command, **env):
        log = open(self.dir / f"{name}.log", "a")
        proc = subprocess.Popen([str(c) for c in command], env={**self.env, **env}, stdout=log,
                                stderr=log, start_new_session=True)
        self.procs.append(proc)
        return proc

    def client(self, name, command):
        """A program in the compositor, as any app."""
        return self.start(name, command, WAYLAND_DISPLAY=self.wayland, HUBIO_WAYLAND="1",
                          HUBIO_COMPOSITOR_SOCKET=str(self.control_sock))

    def wait(self, ready, what, seconds=30):
        end = time.time() + seconds
        while time.time() < end:
            if ready():
                return
            time.sleep(0.05)
        raise SystemExit(f"{what} did not come (logs in {self.dir})")

    def x(self, *args, check=True):
        return subprocess.run(["xdotool", *args], env=self.env, check=check, text=True,
                              capture_output=True).stdout.strip()

    @staticmethod
    def ask(path, body):
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(10)
            s.connect(str(path))
            s.sendall((json.dumps(body) + "\n").encode())
            return json.loads(s.makefile().readline())

    def open_core(self):
        """The core, but an app's Pulse lives without its window: the shell
        says which apps are open, and no app is open in these measurements."""
        path = self.dir / "open.sock"
        server = socket.socket(socket.AF_UNIX)
        server.bind(str(path))
        server.listen(64)

        def serve(client):
            with client, socket.socket(socket.AF_UNIX) as up:
                up.connect(str(self.sock))
                back = up.makefile("rb")
                for line in client.makefile("rb"):
                    if b"open_apps" in line:
                        request = json.loads(line)
                        request["params"].pop("open_apps", None)
                        line = (json.dumps(request) + "\n").encode()
                    up.sendall(line)
                    client.sendall(back.readline())

        def accept():
            while True:
                threading.Thread(target=serve, args=(server.accept()[0],), daemon=True).start()

        threading.Thread(target=accept, daemon=True).start()
        return path

    def core(self, method, **params):
        answer = self.ask(self.sock, {"method": method, "params": params})
        if not answer.get("ok"):
            raise SystemExit(f"{method}: {answer.get('error')}")
        return answer.get("result")

    def control(self, op, **params):
        return self.ask(self.control_sock, {"op": op, **params})

    def pulse(self, **what):
        """What an app shows in Pulse."""
        return self.core("app_tool", app=TIMER, name="pulse_set", arguments=what)

    def clear(self):
        return self.core("app_tool", app=TIMER, name="pulse_clear", arguments={})

    def shot(self, path):
        subprocess.run(["import", "-window", "root", str(path)], env=self.env, check=True)

    def child(self, name):
        """The process of a program the compositor started."""
        for p in descendants(self.compositor.pid):
            try:
                if name in Path(f"/proc/{p}/cmdline").read_text().replace("\0", " "):
                    if p != self.compositor.pid:
                        return p
            except OSError:
                pass
        return None

    def images(self, pid, since, until):
        """When this program gave a new image, in ms, between two instants."""
        times = []
        for line in self.commits.read_text().splitlines():
            at, _, who = line.partition(" ")
            if who == str(pid) and since <= int(at) <= until:
                times.append(int(at) / 1000)
        return times

    def close(self):
        for proc in reversed(self.procs):
            try:
                os.killpg(proc.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        time.sleep(0.3)
        for proc in self.procs:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        shutil.rmtree(self.dir, ignore_errors=True)


def cpu_by_thread(pid):
    """Processor time per kind of thread: drawing in software, or the rest."""
    kinds = {"software drawing": 0.0, "the rest": 0.0}
    for p in descendants(pid):
        for stat in Path(f"/proc/{p}/task").glob("*/stat"):
            try:
                head, tail = stat.read_text().rsplit(")", 1)
            except OSError:
                continue
            fields = tail.split()
            kind = "software drawing" if "llvmpipe" in head or "lvp" in head else "the rest"
            kinds[kind] += (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
    return kinds
