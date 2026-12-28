#!/usr/bin/env python3
"""pictures.py [NAME...]: the window in the states of the mockups, dark and light, in shots/."""
import sys
import time

from lab import APP, GROUPS, SAMPLES, Lab, snippet, t

OFFICE = t("200 Harbor Street, Suite 4\nMarlow Falls, OR 97000")
HOME = snippet(1, "Home address", ";addr", [t("48 Juniper Lane\nMarlow Falls, OR 97000")])
INSERT = (1010, 147)
DATE_ENTRY = (950, 209)
TIME_ENTRY = (950, 246)
SNIPPET_ENTRY = (950, 309)
BLANK_ENTRY = (950, 350)
CHOICE_ENTRY = (950, 383)
WORDS = "approved\ndeclined\ndelayed"
# The same in the narrow window.
NARROW = [(230, 130), (405, 267)]
ANSWER = snippet(9, "Return answer", ";ans", [
    t("Hi "), {"blank": "Name"}, t(",\n\nYour return was "), {"choice": {"name": "Answer", "of": ["approved", "declined"]}},
    t(". Please send it back by "), {"date": {"format": "automatic", "add": 14, "unit": "days"}}, t(".\n\n"),
    {"snippet": 6}], 2)
NAMELESS = snippet(10, "", ";re", [t("Hi "), {"blank": "Name"}, t(", thank you.")], 2)


def conflict(abbreviation):
    return [snippet(9, "Office address", abbreviation, [OFFICE], 1), *SAMPLES]


STATES = {
    # name: (snippets, groups, open, offer answered, window, clicks)
    "main": (SAMPLES, GROUPS, 8, True, (1100, 720), []),
    "insert": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT]),
    "date": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT, DATE_ENTRY]),
    "datelater": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT, DATE_ENTRY, (425, 247), (413, 325)]),
    "snippet": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT, SNIPPET_ENTRY]),
    "datenarrow": (SAMPLES, GROUPS, 8, True, (460, 720), [*NARROW, (290, 313)]),
    "snippetnarrow": (SAMPLES, GROUPS, 8, True, (460, 720), [*NARROW, (300, 412)]),
    "blank": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT, BLANK_ENTRY, "Name"]),
    "blanknarrow": (SAMPLES, GROUPS, 8, True, (460, 720), [*NARROW, (300, 454), "Name"]),
    "choice": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT, CHOICE_ENTRY, "Answer", (565, 408), WORDS]),
    "choicenarrow": (SAMPLES, GROUPS, 8, True, (460, 720), [*NARROW, (300, 487), "Answer", (230, 408), WORDS]),
    "insertnarrow": (SAMPLES, GROUPS, 8, True, (460, 720), NARROW),
    "pieces": ([NAMELESS, ANSWER, *SAMPLES], GROUPS, 9, True, (1100, 720), []),
    "piecesnarrow": ([NAMELESS, ANSWER, *SAMPLES], GROUPS, 9, True, (460, 720), [(230, 130)]),
    "piecesnarrowlist": ([NAMELESS, ANSWER, *SAMPLES], GROUPS, 9, True, (460, 720), []),
    "time": (SAMPLES, GROUPS, 8, True, (1100, 720), [INSERT, TIME_ENTRY]),
    "empty": ([], [], None, False, (1100, 720), []),
    "offer": ([HOME], [], 1, False, (1100, 720), []),
    "same": (conflict(";addr"), GROUPS, 9, True, (1100, 720), []),
    "start": (conflict(";ad"), GROUPS, 9, True, (1100, 720), []),
    "narrow": (SAMPLES, GROUPS, 8, True, (460, 720), []),
    "narrowedit": (SAMPLES, GROUPS, 8, True, (460, 720), [(230, 130)]),
}

for name in sys.argv[1:] or STATES:
    snippets, groups, opened, answered, size, clicks = STATES[name]
    for theme in ("dark", "light"):
        lab = Lab(dark=theme == "dark")
        try:
            if snippets:
                lab.write(snippets, groups)
            if opened:
                lab.cfg(APP, "open", f"Some({opened})")
            lab.cfg(APP, "offer_answered", str(answered).lower())
            lab.app(size=size)
            for step in clicks:
                if isinstance(step, str):
                    lab.type(step)
                else:
                    lab.click_in(*step)
            time.sleep(1)
            print(lab.shot(f"{name}-{theme}", window=True))
        finally:
            lab.stop()
