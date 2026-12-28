"""The app in a hidden desktop, for checks and pictures. Never the live desktop: see the Desk class it uses.

The programs come from target/debug, or from SHORTHAND_BIN's folder.
"""
import itertools, json, os, signal, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
SIBLING = os.path.join(os.path.dirname(REPO), "cosmic-ext-characters", "tools")
sys.path.insert(0, SIBLING)
import caret_lab  # noqa: E402

caret_lab.SHOTS = os.path.join(REPO, "shots")
BIN = os.environ.get("SHORTHAND_BIN", f"{REPO}/target/debug/cosmic-ext-shorthand")
APP = "dev.kuiperbelt.Shorthand"
TARGET = f"{SIBLING}/insert-target.py"
OUTPUT = (1720, 1120)
WINDOW = (1100, 720)


def t(s):
    return {"text": s}


DATE, CLIP, CURSOR = {"date": "automatic"}, "clipboard", "cursor"
SHIP = [t("Hi "), CURSOR, t(",\n\nThanks for writing. Your order shipped on "), DATE, t(", and you can follow it here: "),
        CLIP, t("\n\nBest,\nSam")]


def snippet(n, name, abbreviation, text, group=None, on=True):
    s = dict(id=n, name=name, abbreviation=abbreviation, text=text, on=on)
    if group:
        s["group"] = group
    return s


GROUPS = [dict(id=1, name="Work"), dict(id=2, name="Customers"), dict(id=3, name="Home")]
SAMPLES = [
    snippet(8, "Order shipped", ";ship", SHIP, 2),
    snippet(7, "Home address", ";addr", [t("48 Juniper Lane\nMarlow Falls, OR 97000")], 3),
    snippet(6, "Email signature", ";sig", [t("Best regards, Sam Rivera")], 1),
    snippet(5, "Meeting link", ";meet", [t("https://meet.example.com/sam-rivera")], 1),
    snippet(4, "Phone number", ";tel", [t("(555) 014-2837")], 3),
    snippet(3, "Thanks, got it", ";ty", [t("Thanks, I got it and will reply by Friday.")], 2),
    snippet(2, "Return steps", ";ret", [t("To send it back, pack it in the box")], 2, on=False),
    snippet(1, "Today’s date", ";td", [DATE], 1),
]


NUMBERS = itertools.count()


class Lab:
    def __init__(self, dark=True, size=OUTPUT):
        # A name of its own for each, so none meets what another left behind.
        self.d = d = caret_lab.Desk("cosmic", size=size, name=f"x{next(NUMBERS)}")
        self.cfg("com.system76.CosmicTheme.Mode", "is_dark", "true" if dark else "false")
        self.cfg("com.system76.CosmicTk", "icon_theme", '"Cosmic"')
        self.file = f"{d.dir}/data/cosmic-ext-shorthand/snippets.json"

    def cfg(self, app, key, value):
        folder = f"{self.d.dir}/cfg/cosmic/{app}/v1"
        os.makedirs(folder, exist_ok=True)
        with open(f"{folder}/{key}", "w") as f:
            f.write(value)

    def write(self, snippets, groups=()):
        os.makedirs(os.path.dirname(self.file), exist_ok=True)
        with open(self.file + ".new", "w") as f:
            json.dump(dict(version=1, groups=list(groups), snippets=snippets), f)
        os.rename(self.file + ".new", self.file)

    def read(self):
        with open(self.file) as f:
            return json.load(f)

    def spawn(self, name, *args, **extra):
        return self.d.spawn(name, list(args), **extra)

    def app(self, name="app", *args, size=WINDOW, wait=3.0):
        self.cfg(APP, "window", "(%d, %d)" % size)
        p = self.spawn(name, BIN, *args)
        time.sleep(wait)
        return p

    def target(self, name="target", *kind, wait=2.5):
        out = f"{self.d.dir}/{name}.txt"
        self.spawn(name, "python3", "-I", TARGET, out, *kind)
        time.sleep(wait)
        return out

    def keys(self, *cmds):
        self.d.keys(*cmds)

    def type(self, text, gap=0.04):
        names = {" ": "space", ";": "semicolon", ".": "period", "\n": "enter"}
        for c in text:
            key = names.get(c, c.lower())
            self.keys(f"chord shift+{key}" if c.isupper() else f"key {key}", f"wait {gap}")

    def click(self, x, y, wait=0.6):
        self.keys(f"move {x} {y}", "wait 0.4", "down", "wait 0.1", "up", f"wait {wait}")

    def box(self):
        """Where the one window is on the output: x, y, width, height."""
        end = time.time() + 40
        while True:
            path = self.d.shot("whole")
            out = subprocess.run(["magick", path, "-fuzz", "1%", "-trim", "-format", "%X %Y %w %h", "info:"],
                                 text=True, capture_output=True).stdout.split()
            os.remove(path)
            x, y, w, h = (int(v) for v in out)
            if w > 100:
                return x, y, w, h
            if time.time() > end:
                raise SystemExit(f"no window; see {self.d.dir}")
            time.sleep(0.5)

    def click_in(self, x, y, wait=0.8):
        """A click at a point of the window."""
        left, top, _, _ = self.box()
        self.click(left + x, top + y, wait)
        # Out of the picture.
        self.keys("move 5 5", "wait 0.2")

    def shot(self, name, window=False):
        box = self.box() if window else None
        path = self.d.shot(name)
        if box:
            x, y, w, h = box
            subprocess.run(["magick", path, "-crop", f"{w}x{h}+{x}+{y}", "+repage", path], check=True)
        return path

    def log(self, name):
        with open(f"{self.d.dir}/{name}.log", errors="replace") as f:
            return f.read()

    def own(self, word=""):
        """The pids of the processes that have this desk's runtime folder, detached ones included."""
        mine = f"XDG_RUNTIME_DIR={self.d.dir}/run".encode()
        found = []
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/environ", "rb") as f:
                    env = f.read().split(b"\0")
                with open(f"/proc/{pid}/cmdline", "rb") as f:
                    words = f.read().replace(b"\0", b" ").decode(errors="replace")
            except OSError:
                continue
            if mine in env and word in words:
                found.append(int(pid))
        return found

    def stop(self):
        for pid in self.own():
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        self.d.stop()
