#!/usr/bin/env python3
"""check.py [NAME...]: real typing into real programs in a hidden desktop. Prints PASS or FAIL for each."""
import datetime, os, socket, sys, time

from lab import APP, BIN, DATE, CLIP, CURSOR, WINDOW, Lab, snippet, t

ADDRESS = snippet(1, "Home address", ";addr", [t("48 Juniper Lane\nMarlow Falls, OR 97000")])
JOINED = "48 Juniper Lane Marlow Falls, OR 97000"
MEET = snippet(2, "Meeting link", ";meet", [t("https://meet.example.com/sam")])
FAILED = []


def today():
    d = datetime.date.today()
    return f"{d:%B} {d.day}, {d.year}"


def read(path):
    try:
        with open(path) as f:
            return f.read()
    except OSError:
        return ""


def check(what, got, want):
    ok = got == want
    print("PASS" if ok else "FAIL", what, "" if ok else f"got {got!r}, wanted {want!r}", flush=True)
    if not ok:
        FAILED.append(what)


def served(lab):
    return bool(lab.own(" serve "))


def clear(lab):
    lab.keys("chord ctrl+a", "key delete", "wait 0.3")


def made_by_typing(lab):
    """A snippet made in the window expands right after, and with the window closed."""
    lab.app()
    lab.keys("chord ctrl+n", "wait 0.8")
    lab.type("addr")
    lab.click_in(700, 250)
    lab.type("hello from shorthand")
    time.sleep(1.5)
    out = lab.target()
    lab.type(";addr")
    time.sleep(1)
    check("typed snippet expands with the window open", read(out), "hello from shorthand")
    os.killpg(lab.d.procs["app"].pid, 15)
    time.sleep(1.5)
    clear(lab)
    lab.type(";addr")
    time.sleep(1)
    check("and with the window closed", read(out), "hello from shorthand")
    lab.shot("check-typed")


def markers(lab):
    """Date, clipboard and the cursor's place."""
    lab.write([snippet(1, "Reply", ";re", [t("Hi "), CURSOR, t(", sent "), DATE, t(": "), CLIP])])
    lab.spawn("copy", "wl-copy", "--foreground", "https://example.com/t/42")
    lab.spawn("serve", BIN, "serve")
    time.sleep(1.5)
    out = lab.target()
    lab.type(";re")
    time.sleep(1.5)
    check("date and clipboard", read(out), f"Hi , sent {today()}: https://example.com/t/42")
    lab.type("Jo")
    time.sleep(0.5)
    check("the cursor is where it was put", read(out), f"Hi Jo, sent {today()}: https://example.com/t/42")


def switched_off(lab):
    lab.write([ADDRESS, MEET])
    lab.spawn("serve", BIN, "serve")
    time.sleep(1.5)
    out = lab.target()
    lab.type(";meet")
    time.sleep(1)
    check("on", read(out), MEET["text"][0]["text"])
    lab.write([ADDRESS, dict(MEET, on=False)])
    time.sleep(1)
    clear(lab)
    lab.type(";meet")
    time.sleep(1)
    check("switched off stops at once", read(out), ";meet")
    lab.write([dict(ADDRESS, on=False), dict(MEET, on=False)])
    time.sleep(4)
    check("serve ends when nothing is on", served(lab), False)


ASKS = [t("Hi "), {"blank": "Name"}, t(", "), {"choice": {"name": "Answer", "of": ["yes", "no"]}}, t(".")]


def form(lab):
    """A typed abbreviation whose snippet asks for a blank and a choice, and its cancel: one that expands at its last
    letter, and one that waits for the word to end."""
    lab.write([snippet(1, "Answer", ";ans", ASKS), snippet(2, "Answer", "ans", ASKS),
               snippet(3, "Here", "cur", [t("A "), CURSOR, t(" "), {"blank": "Name"}])])
    lab.spawn("serve", BIN, "serve")
    time.sleep(1.5)
    out = lab.target()
    for typed, ending in ((";ans", ""), ("ans ", " ")):
        clear(lab)
        lab.type(typed)
        time.sleep(3)
        check(f"typing {typed!r} opens the form", bool(lab.own(" fill ")), True)
        check("the abbreviation is taken away", read(out), "")
        lab.type("Jo")
        lab.keys("key tab", "key right", "wait 0.5")
        lab.shot("check-form")
        lab.keys("key enter", "wait 2")
        check("the filled text goes into the program", read(out), "Hi Jo, no." + ending)
        clear(lab)
        lab.type(typed)
        time.sleep(3)
        lab.keys("key esc", "wait 3")
        check("canceling puts back what was typed", read(out), typed)
        check("and it does not open again", bool(lab.own(" fill ")), False)
    clear(lab)
    lab.type("cur ")
    time.sleep(3)
    lab.type("Jo")
    lab.keys("key enter", "wait 2")
    lab.type("x")
    time.sleep(0.5)
    check("the cursor is where it was put, before what ended the word", read(out), "A x Jo ")


def form_terminal(lab):
    """The same in a terminal."""
    lab.write([snippet(1, "Answer", ";ans", ASKS), snippet(2, "Answer", "ans", ASKS)])
    lab.spawn("serve", BIN, "serve")
    time.sleep(1)
    lab.spawn("term", "cosmic-term")
    time.sleep(4)
    for name, typed, ending in (("first", ";ans", ""), ("second", "ans ", " ")):
        for what, keys, want in (("filled", "key enter", "Hi Jo, yes." + ending), ("canceled", "key esc", typed)):
            out = f"{lab.d.dir}/{name}{what}.txt"
            with open(f"{lab.d.dir}/home/{name}{what}", "w") as f:
                f.write(f"cat >{out}\n")
            lab.type(f"sh {name}{what}\n")
            time.sleep(1)
            lab.type(typed)
            time.sleep(3)
            if what == "filled":
                lab.type("Jo")
            lab.keys(keys, "wait 2.5")
            lab.shot(f"check-form-terminal-{name}-{what}")
            lab.keys("key enter", "wait 0.5", "chord ctrl+d", "wait 1")
            check(f"in cosmic-term, {typed!r} {what}", read(out), want + "\n")


def set_up_shortcut(lab):
    """Presses Set up in the window, then closes it."""
    lab.cfg(APP, "offer_answered", "false")
    lab.app()
    _, _, width, height = lab.box()
    lab.click_in(width - 65, height - 45, wait=2)
    os.killpg(lab.d.procs["app"].pid, 15)
    time.sleep(1)


def press_shortcut(lab):
    lab.keys("press super", "press shift", "key semicolon", "release shift", "release super", "wait 2.5")


def popup(lab):
    lab.write([snippet(3, "Order shipped", ";ship", [t("Your order shipped")]), MEET, ADDRESS])
    set_up_shortcut(lab)
    out = lab.target()
    lab.type("Link ")
    press_shortcut(lab)
    check("Super+Shift+; opens the popup", bool(lab.own(" search ")), True)
    lab.type("me")
    time.sleep(0.5)
    lab.shot(f"popup-{'dark' if lab.dark else 'light'}")
    lab.keys("key enter", "wait 2")
    check("the popup inserts into the field that had the focus", read(out), "Link " + MEET["text"][0]["text"])
    lab.type("x")
    time.sleep(0.5)
    check("the field has the keyboard again", read(out), "Link " + MEET["text"][0]["text"] + "x")
    press_shortcut(lab)
    lab.keys("key esc", "wait 1")
    check("Esc closes it", bool(lab.own(" search ")), False)


def terminal(lab):
    lab.write([ADDRESS])
    lab.spawn("serve", BIN, "serve")
    time.sleep(1)
    lab.spawn("term", "cosmic-term")
    time.sleep(4)
    for how in ("typed", "popup"):
        out = f"{lab.d.dir}/{how}.txt"
        # A script, so that only letters have to be typed.
        with open(f"{lab.d.dir}/home/{how}", "w") as f:
            f.write(f"cat >{out}\n")
        lab.type(f"sh {how}\n")
        time.sleep(1)
        if how == "typed":
            lab.type(";addr")
        else:
            lab.spawn("search", BIN, "search")
            time.sleep(2.5)
            lab.keys("key enter")
        time.sleep(2)
        lab.shot(f"check-terminal-{how}")
        lab.keys("key enter", "wait 0.5", "chord ctrl+d", "wait 1")
        check(f"into cosmic-term as one line, {how}", read(out), JOINED + "\n")


def alt_tab(lab):
    """The switcher takes the keyboard from the typing service without telling it. Afterward a snippet still expands, and
    letting go of a shortcut is still noticed: an app may have the microphone open until then."""
    lab.write([ADDRESS])
    lab.spawn("serve", BIN, "serve")
    time.sleep(1)
    out = lab.target()
    lab.spawn("launcher", "cosmic-launcher")
    lab.keys("wait 3", "key esc", "wait 1")
    lab.type("hi ;addr ")
    # The shortcut of the switcher is not set in the hidden desktop.
    lab.keys("press alt", "wait 0.1")
    lab.spawn("switcher", "cosmic-launcher", "alt-tab")
    lab.keys("wait 1.5", "release alt", "wait 1", "key esc", "wait 1.5")
    clear(lab)
    lab.type(";addr")
    time.sleep(1)
    check("a snippet after Alt+Tab", read(out), ADDRESS["text"][0]["text"])
    with socket.socket(socket.AF_UNIX) as s:
        run = f"{lab.d.dir}/run"
        s.connect(f"{run}/" + next(f for f in os.listdir(run) if f.startswith("cosmic-ext-typing") and f.endswith(".sock")))
        s.settimeout(2)
        lab.keys("press super", "key d")
        s.sendall(b'{"n":1,"do":"hold","on":true}\n')
        time.sleep(0.4)
        early = s.recv(4096)
        lab.keys("release super")
        try:
            late = s.recv(4096)
        except TimeoutError:
            late = b""
    check("a shortcut let go after Alt+Tab", (b"let-go" in early, b"let-go" in late), (False, True))


def code_editor(lab):
    """VS Code without a text field: one line, and the cursor at its place."""
    lab.write([snippet(1, "Greeting", "hey", [t("Hi "), CURSOR, t(",\n\nSee you.\nSam")])])
    lab.spawn("serve", BIN, "serve")
    file = f"{lab.d.dir}/home/a.txt"
    open(file, "w").close()
    lab.spawn("code", "code", "--no-sandbox", f"--user-data-dir={lab.d.dir}/code", "--ozone-platform=wayland",
              "--password-store=basic", "--disable-gpu", "--skip-welcome", file)
    time.sleep(14)
    lab.type("hey bob")
    time.sleep(0.5)
    lab.keys("key end", "key enter")
    lab.spawn("search", BIN, "search")
    time.sleep(2.5)
    lab.keys("key enter", "wait 1.5")
    lab.type("bob")
    lab.keys("chord ctrl+s", "wait 1.5")
    lab.shot("check-code")
    typed, _, chosen = read(file).partition("\n")
    check("into VS Code, typed", typed, "Hi bob, See you. Sam ")
    check("into VS Code, popup", chosen, "Hi bob, See you. Sam")


def password(lab):
    lab.write([ADDRESS])
    lab.spawn("serve", BIN, "serve")
    time.sleep(1)
    out = lab.target("target", "password")
    lab.type(";addr")
    time.sleep(1.5)
    check("a password field gets nothing when typing", read(out), ";addr")
    lab.spawn("search", BIN, "search")
    time.sleep(2.5)
    lab.keys("key enter", "wait 1.5")
    lab.shot("check-password-popup")
    check("nor from the popup", read(out), ";addr")


CHECKS = [made_by_typing, markers, switched_off, form, form_terminal, popup, terminal, alt_tab, code_editor, password]

for run in CHECKS if __name__ == "__main__" else []:
    if sys.argv[1:] and run.__name__ not in sys.argv[1:]:
        continue
    for dark in (True, False) if run is popup else (True,):
        lab = Lab(dark=dark)
        lab.dark = dark
        print(f"== {run.__name__} ({lab.d.dir})", flush=True)
        try:
            run(lab)
        except (SystemExit, Exception) as e:
            print("FAIL", run.__name__, repr(e))
            FAILED.append(run.__name__)
        finally:
            lab.stop()
if __name__ == "__main__":
    print("failed:", FAILED or "nothing")
