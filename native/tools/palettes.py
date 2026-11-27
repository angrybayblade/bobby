#!/usr/bin/env python3
"""Bobby's styles, from the web app's own tokens (public/app/theme.css), for the native app.

Writes desktop/assets/warm.json and desktop/assets/silverpoint.json (the component library's themes, built from the
GitHub one by role) and desktop/src/palettes.rs (the colours Bobby's own drawing uses, for all three styles).
Run it again when theme.css changes:  python3 native/tools/palettes.py
"""
import json, re, pathlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
NATIVE = ROOT / "native"
css = (ROOT / "public/app/theme.css").read_text()

def block(selector):
    m = re.search(re.escape(selector) + r"\s*{(.*?)}", css, re.S)
    return dict(re.findall(r"--([\w-]+):\s*([^;]+);", m.group(1)))

TOKENS = {
    ("warm", "dark"): block('[data-theme="dark"]'),
    ("warm", "light"): block('[data-theme="light"]'),
    ("github", "dark"): block('[data-palette="github"][data-theme="dark"]'),
    ("github", "light"): block('[data-palette="github"][data-theme="light"]'),
    ("silverpoint", "dark"): block('[data-palette="silverpoint"][data-theme="dark"]'),
    ("silverpoint", "light"): block('[data-palette="silverpoint"][data-theme="light"]'),
}

def hexa(value, alpha=None):
    """A token as #rrggbb[aa]; `alpha` (0..1) replaces its own."""
    value = value.strip()
    if value.startswith("var("):
        raise ValueError(value)
    m = re.match(r"rgba\((\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\)", value)
    if m:
        r, g, b, a = int(m[1]), int(m[2]), int(m[3]), float(m[4])
    else:
        h = value.lstrip("#")
        r, g, b = int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)
        a = int(h[6:8], 16) / 255 if len(h) == 8 else 1.0
    a = a if alpha is None else alpha
    return f"#{r:02x}{g:02x}{b:02x}" + ("" if a >= 1 else f"{round(a * 255):02x}")

def token(t, name, fallback=None):
    v = t.get(name)
    if v is None or v.startswith("var("):
        v = t[fallback] if fallback else None
    return v

# The component library's colours, each from a token (and an alpha, if it wants one).
ROLES = {
    "background": "bg", "foreground": "text", "border": "line", "input.border": "line", "ring": ("focus", "signal"),
    "caret": "text", "accent.background": ("raised",), "accent.foreground": "text",
    "muted.background": "raised", "muted.foreground": "muted", "popover.background": "surface", "popover.foreground": "text",
    "primary.background": "signal", "primary.hover.background": "signal", "primary.active.background": "signal",
    "primary.foreground": "signal-ink", "secondary.background": "raised", "secondary.hover.background": "line-soft",
    "secondary.active.background": "line", "secondary.foreground": "text", "danger.background": "risk",
    "danger.foreground": "signal-ink", "success.background": "ok", "success.foreground": "signal-ink",
    "warning.background": "signal", "warning.foreground": "signal-ink", "info.background": "signal",
    "info.foreground": "signal-ink", "link": "signal", "link.hover": "signal", "link.active": "signal",
    "selection.background": ("signal", 0.35), "list.background": "bg", "list.hover.background": "raised",
    "list.active.background": "signal-soft", "list.active.border": "signal", "list.even.background": "bg",
    "list.head.background": "raised", "sidebar.background": "bg", "sidebar.foreground": "text", "sidebar.border": "line",
    "sidebar.accent.background": "raised", "sidebar.accent.foreground": "text", "tab.background": "bg",
    "tab.foreground": "muted", "tab.active.background": "surface", "tab.active.foreground": "text",
    "tab_bar.background": "bg", "tab_bar.segmented.background": "raised", "title_bar.background": "bg",
    "title_bar.border": "line", "status_bar.background": "bg", "status_bar.border": "line",
    "scrollbar.background": ("bg", 0.0), "scrollbar.thumb.background": ("faint", 0.6),
    "scrollbar.thumb.hover.background": ("faint", 0.8), "progress_bar.background": "signal", "window.border": "line",
    "base.red": "risk", "base.red.light": "risk-soft", "base.green": "ok", "base.green.light": "add-tint",
    "base.blue": "signal", "base.blue.light": "signal-soft", "base.yellow": "signal", "base.yellow.light": "target",
    "base.magenta": "hl-type", "base.magenta.light": ("hl-type", 0.15), "base.cyan": "hl-fn", "base.cyan.light": ("hl-fn", 0.15),
}
HIGHLIGHT = {
    "editor.foreground": "text", "editor.background": "surface", "editor.active_line.background": "raised",
    "editor.line_number": "faint", "editor.active_line_number": "text", "editor.invisible": "line",
    "conflict": "risk", "created": "ok", "created.background": "add-tint", "deleted": "risk",
    "deleted.background": "del-tint", "modified": "signal", "modified.background": "target", "hidden": "muted",
    "hint": "muted", "predictive": "faint", "warning": "signal",
}
SYNTAX = {
    "attribute": "hl-attr", "boolean": "hl-num", "comment": "hl-com", "comment.doc": "hl-com", "constant": "hl-num",
    "constructor": "hl-type", "embedded": "text", "function": "hl-fn", "keyword": "hl-kw", "link_text": "signal",
    "link_uri": "signal", "number": "hl-num", "operator": "hl-kw", "property": "hl-attr", "punctuation": "text",
    "string": "hl-str", "string.escape": "hl-num", "string.regex": "hl-str", "string.special": "hl-num",
    "tag": "hl-kw", "text.literal": "hl-str", "title": "hl-fn", "type": "hl-type", "variable": "text",
    "variable.special": "hl-num",
}

def pick(t, role):
    if isinstance(role, tuple):
        name = role[0]
        alpha = role[1] if len(role) > 1 and isinstance(role[1], float) else None
        fallback = role[1] if len(role) > 1 and isinstance(role[1], str) else None
        return hexa(token(t, name, fallback) or t["raised"], alpha)
    return hexa(token(t, role, "raised"))

def theme(style, mode):
    github = json.loads((NATIVE / "desktop/assets/github.json").read_text())
    base = next(x for x in github["themes"] if x["mode"] == mode)
    t = TOKENS[(style, mode)]
    t.setdefault("surface", t["bg"])
    colors = dict(base["colors"])
    for key, role in ROLES.items():
        colors[key] = pick(t, role)
    highlight = dict(base["highlight"])
    for key, role in HIGHLIGHT.items():
        highlight[key] = pick(t, role)
    highlight["syntax"] = {k: dict(v, color=pick(t, SYNTAX.get(k, "text"))) for k, v in base["highlight"]["syntax"].items()}
    name = {"warm": "Warm", "silverpoint": "Silverpoint"}[style]
    return {"name": f"{name} {mode.title()}", "mode": mode, "colors": colors, "highlight": highlight}

for style in ("warm", "silverpoint"):
    doc = {"name": style.title(), "author": "Bobby (from public/app/theme.css)", "themes": [theme(style, "light"), theme(style, "dark")]}
    (NATIVE / f"desktop/assets/{style}.json").write_text(json.dumps(doc, indent=2) + "\n")

# Bobby's own palette: the names its stylesheet gives them. `warn` and `note` aren't tokens of their own in the web app's
# own styles: GitHub's attention and done colours there, the signal and the type colour in the others.
LOOK = ["bg", "raised", "line", "line-soft", "text", "muted", "faint", "signal", "signal-ink", "signal-soft", "risk", "ok", "hunk"]
EXTRA = {("github", "dark"): ("#d29922", "#ab7df8"), ("github", "light"): ("#9a6700", "#8250df")}
def rgba(h):
    h = h.lstrip("#")
    return "0x" + (h + "ff" if len(h) == 6 else h)
lines = ["//! Generated by native/tools/palettes.py from public/app/theme.css: Bobby's own colours in each style. Don't edit.", "",
         "/// bg, raised, line, line_soft, text, muted, faint, signal, signal_ink, signal_soft, risk, ok, hunk, warn, note; as",
         "/// 0xRRGGBBAA.", "pub type Colours = [u32; 15];", ""]
for style in ("github", "warm", "silverpoint"):
    for mode in ("dark", "light"):
        t = TOKENS[(style, mode)]
        vals = [hexa(token(t, k, "raised")) for k in LOOK]
        warn, note = EXTRA.get((style, mode), (hexa(t["signal"]), hexa(t["hl-type"])))
        vals += [warn, note]
        lines.append(f"pub const {style.upper()}_{mode.upper()}: Colours = [{', '.join(rgba(v) for v in vals)}];")
(NATIVE / "desktop/src/palettes.rs").write_text("\n".join(lines) + "\n")
print("wrote warm.json, silverpoint.json, palettes.rs")
