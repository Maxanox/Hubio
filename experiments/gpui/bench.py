#!/usr/bin/env python3
"""GPUI next to Servo, same compositor, same core, same screen (1280x800).

    python3 bench.py [start] [pulse] [rows] [--rounds N]

No GPU here: both draw with Mesa's software renderers (llvmpipe for Servo,
lavapipe for GPUI). Compare the two columns, not the values with a real
machine.
"""

import statistics, sys, time
from lab import *

SHELL = BIN / "hubio-shell"
ENGINES = [e for e in ("GPUI", "Servo") if e.lower() not in os.environ.get("SKIP", "")]
UI = Path(os.environ.get("HUBIO_UI", ROOT / "ui/build"))


def servo_app(lab, name):
    return [SHELL, "--engine", "servo", "--socket", lab.sock, "--components", LAB / "compare",
            "--app", f"org.hubio.lab-{name}", "--url", f"hubio://app/org.hubio.lab-{name}/"]


def servo_home():
    return [SHELL, "--engine", "servo", "--ui", UI, "--components", ROOT / "components"]


def use(lab, pids, seconds):
    """Processor used by each program over a while, in % of one core."""
    before, start = [cpu(p) for p in pids], time.time()
    time.sleep(seconds)
    spent = time.time() - start
    return [100 * (cpu(p) - b) / spent for p, b in zip(pids, before)]


def use_by_kind(pid, seconds):
    """The same, apart from what a graphics card would do."""
    before = cpu_by_thread(pid)
    time.sleep(seconds)
    after = cpu_by_thread(pid)
    return ", ".join(f"{100 * (after[k] - before[k]) / seconds:.0f} % {k}" for k in after)


def pace(times):
    gaps = [b - a for a, b in zip(times, times[1:])]
    if not gaps:
        return f"{len(times)} images"
    late = sorted(gaps)[int(len(gaps) * 0.95)]
    rate = 1000 * len(gaps) / (times[-1] - times[0])
    return f"{rate:.0f} images/s, 95% of gaps under {late:.0f} ms, worst {max(gaps):.0f} ms"


def drawn(lab, area):
    """Has something been drawn there: more than a flat background?"""
    out = subprocess.run(["import", "-window", "root", "-crop", area, "+repage", "-format", "%k", "info:"],
                         env=lab.env, capture_output=True, text=True).stdout
    return out.strip().isdigit() and int(out) > 8


def start(rounds):
    """From the launch to the text on screen, then memory and rest."""
    clock = "400x120+440+120"
    pieces = {
        "GPUI pulse": (lambda l: ["--overlay", f"{GPUI} pulse"], "300x30+490+5"),
        "GPUI lock": (lambda l: ["--lock", f"{GPUI} lock"], clock),
        "Servo lock": (lambda l: ["--lock"], clock),
    }
    for name, (args, area) in pieces.items():
        firsts, memory, rest = [], [], []
        for _ in range(rounds):
            servo = name.startswith("Servo")
            lab = Lab([] if servo else args(None))
            if name == "GPUI pulse":
                # Kill it: the compositor starts it again, and we time that.
                time.sleep(2)
                os.kill(lab.child("hubio-gpui-lab"), signal.SIGKILL)
                lab.wait(lambda: not drawn(lab, area), "its end")
            since = time.time()
            if servo:
                pid = lab.client("lock", servo_app(lab, "lock")).pid
            elif name == "GPUI lock":
                lab.control("lock")
            lab.wait(lambda: drawn(lab, area), name)
            firsts.append(1000 * (time.time() - since))
            pid = pid if servo else lab.child("hubio-gpui-lab")
            time.sleep(4)
            memory.append(pss(pid))
            rest += use(lab, [pid], 4)
            lab.shot(LAB / f"shots/{name.lower().replace(' ', '-')}.png")
            lab.close()
        report(name, firsts, memory, rest)


def report(name, firsts, memory, rest):
    middle = statistics.median
    print(f"{name:12} on screen in {middle(firsts):5.0f} ms   memory {middle(memory):4.0f} MB   "
          f"at rest {middle(rest):4.1f} % of a core", flush=True)


def pulse(rounds):
    """Pulse at rest, with music (a loop), and changing shape."""
    for engine in ENGINES:
        if engine == "GPUI":
            lab = Lab(["--overlay", f"{GPUI} pulse"])
            find = lambda: lab.child("hubio-gpui-lab")
        else:
            lab = Lab()
            proc = lab.client("shell", [*servo_home(), "--socket", lab.open_core(), "--user-apps", lab.dir / "apps",
                                        "--web-data", lab.dir / "web"])
            find = lambda: proc.pid
        lab.wait(find, engine)
        pid = find()
        lab.wait(lambda: lab.images(pid, 0, now_us()), engine)
        time.sleep(10 if engine == "Servo" else 3)
        print(f"{engine}: memory {pss(pid):.0f} MB")
        mine, comp = use(lab, [pid, lab.compositor.pid], 6)
        print(f"  rest    {mine:5.1f} % of a core")
        lab.pulse(title="Nightcall", value="Kavinsky", playing=True, controls=["previous", "pause", "next"])
        time.sleep(3)
        lab.shot(LAB / f"shots/pulse-{engine.lower()}.png")
        since = now_us()
        mine, comp = use(lab, [pid, lab.compositor.pid], 8)
        print(f"  music   {mine:5.1f} % of a core, {pace(lab.images(pid, since, now_us()))}")
        print(f"          of which {use_by_kind(pid, 6)}")
        # Changing shape: from the first image of the change, for 600 ms.
        paces = []
        lab.pulse(title="Nightcall", playing=False)
        for i in range(rounds * 2):
            time.sleep(2.5)
            since = now_us()
            if i % 2:
                lab.pulse(title="Nightcall", value="Kavinsky", playing=False)
            else:
                lab.clear()
            time.sleep(3)
            times = lab.images(pid, since, now_us())
            # The change is the densest run of images.
            best = max(([u for u in times if t <= u < t + 600] for t in times), key=len, default=[])
            if len(best) > 1:
                gaps = [b - a for a, b in zip(best, best[1:])]
                paces.append((len(best), max(gaps)))
        if paces:
            print(f"  change  {statistics.median(n for n, _ in paces):.0f} images in 600 ms, "
                  f"worst gap {statistics.median(g for _, g in paces):.0f} ms")
        lab.close()


def rows(rounds):
    for name in ("GPUI", "Servo"):
        lab = Lab()
        proc = lab.client("rows", [GPUI, "rows", "--scroll"] if name == "GPUI" else servo_app(lab, "rows"))
        lab.wait(lambda: lab.images(proc.pid, 0, now_us()), name)
        time.sleep(4)
        since = now_us()
        mine, comp = use(lab, [proc.pid, lab.compositor.pid], 8)
        print(f"{name:6} {mine:5.0f} % of a core, {pace(lab.images(proc.pid, since, now_us()))}, "
              f"memory {pss(proc.pid):.0f} MB", flush=True)
        print(f"       of which {use_by_kind(proc.pid, 6)}")
        lab.shot(LAB / f"shots/rows-{name.lower()}.png")
        lab.close()


if __name__ == "__main__":
    args = sys.argv[1:]
    rounds = int(args[args.index("--rounds") + 1]) if "--rounds" in args else 3
    (LAB / "shots").mkdir(exist_ok=True)
    for name, run in (("start", start), ("pulse", pulse), ("rows", rows)):
        if name in args or not [a for a in args if a in ("start", "pulse", "rows")]:
            print(f"== {name}", flush=True)
            run(rounds)
