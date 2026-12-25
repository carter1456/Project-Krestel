#!/usr/bin/env python3
"""Build the standalone, single-file Project Krestel clickable web demo.

Reads (read-only):
  web/index.html, web/styles.css, web/demo-data.js, web/app.js, web/favicon.svg

Writes:
  krestel-web-demo.html  (next to this project's root)

The output inlines the CSS and JS, embeds the favicon as a data: URI, swaps the
Content-Security-Policy for a single-file-safe one (inline script/style allowed,
zero network), and labels the example-data banner as the standalone preview.
Nothing inside web/ is modified. Re-run whenever web/ changes:

  python3 scripts/build-web-demo.py
"""
import base64
import hashlib
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WEB = os.path.join(ROOT, "web")
OUT = os.path.join(ROOT, "krestel-web-demo.html")

DEMO_CSP = ("default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; "
            "img-src data:; connect-src 'none'; font-src 'none'; object-src 'none'; "
            "base-uri 'none'; form-action 'none'")
DEMO_TITLE = "Project Krestel \u2014 Clickable Web Demo"
BANNER_TEXT = ("Standalone clickable preview with fake example data. "
               "Nothing here came from a real radio.")
OLD_BANNER_TEXTS = [
    "Sample sessions for preview. Nothing here came from a real radio.",
    "Sample session for preview. Nothing here came from a real radio.",
]


def read(name):
    with open(os.path.join(WEB, name), "r", encoding="utf-8") as f:
        return f.read()


def safe_script(js):
    """Keep '</script' and '<!--' inside JS from ending or confusing the inline block."""
    js = re.sub(r"</(script)", r"<\/\1", js, flags=re.IGNORECASE)
    js = js.replace("<!--", r"<\!--")
    return js


def safe_style(css):
    return re.sub(r"</(style)", r"<\/\1", css, flags=re.IGNORECASE)


def replace_once(text, pattern, repl, what, flags=0):
    new, n = re.subn(pattern, lambda m: repl, text, flags=flags)
    if n != 1:
        sys.exit("build-web-demo: expected exactly one %s in index.html, found %d" % (what, n))
    return new


def main():
    html = read("index.html")
    css = read("styles.css")
    data_js = read("demo-data.js")
    app_js = read("app.js")
    notes = []

    # 1. Standalone CSP (only in the generated copy).
    html = replace_once(
        html,
        r'<meta http-equiv="Content-Security-Policy" content="[^"]*">',
        '<meta http-equiv="Content-Security-Policy" content="%s">' % DEMO_CSP,
        "CSP meta tag",
    )

    # 2. Title + viewport.
    html = replace_once(html, r"<title>[^<]*</title>", "<title>%s</title>" % DEMO_TITLE, "title")
    if 'name="viewport"' not in html:
        html = html.replace("<head>", '<head>\n  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">', 1)
        notes.append("added viewport meta")

    # 3. Favicon: embed as data: URI (allowed by img-src data:), drop any manifest link.
    fav_path = os.path.join(WEB, "favicon.svg")
    if os.path.exists(fav_path):
        with open(fav_path, "rb") as f:
            fav = base64.b64encode(f.read()).decode("ascii")
        html, n = re.subn(r'<link rel="icon"[^>]*>',
                          '<link rel="icon" href="data:image/svg+xml;base64,%s" type="image/svg+xml">' % fav, html)
        if n:
            notes.append("embedded favicon as data: URI")
    else:
        html = re.sub(r'\s*<link rel="icon"[^>]*>', "", html)
    html = re.sub(r'\s*<link rel="manifest"[^>]*>', "", html)

    # 4. Inline CSS.
    html = replace_once(
        html,
        r'<link rel="stylesheet" href="styles\.css">',
        "<style>\n/* inlined from web/styles.css */\n" + safe_style(css).strip() + "\n  </style>",
        "stylesheet link",
    )

    # 5. Banner label for the standalone preview (HTML placeholder + the text app.js sets at boot).
    for old in OLD_BANNER_TEXTS:
        html = html.replace(old, BANNER_TEXT)
    hits = sum(app_js.count(old) for old in OLD_BANNER_TEXTS)
    for old in OLD_BANNER_TEXTS:
        app_js = app_js.replace(old, BANNER_TEXT)
    if hits == 0:
        notes.append("WARNING: banner text in app.js not found; banner wording left as-is")
    else:
        notes.append("relabelled example banner as standalone preview (%d place(s) in app.js)" % hits)

    # 6. Inline JS (demo data first, then app), placed where the external tags were.
    html = replace_once(
        html,
        r'<script src="demo-data\.js" defer></script>',
        "<script>\n/* inlined from web/demo-data.js */\n" + safe_script(data_js).strip() + "\n  </script>",
        "demo-data.js script tag",
    )
    html = replace_once(
        html,
        r'<script src="app\.js" defer></script>',
        "<script>\n/* inlined from web/app.js */\n" + safe_script(app_js).strip() + "\n  </script>",
        "app.js script tag",
    )

    # 7. Generator stamp (source hashes so a stale demo is easy to spot).
    stamp = " ".join(
        "%s=%s" % (n, hashlib.sha256(read(n).encode("utf-8")).hexdigest()[:12])
        for n in ("index.html", "styles.css", "demo-data.js", "app.js")
    )
    html = html.replace("<!DOCTYPE html>", "<!DOCTYPE html>\n<!-- Built by scripts/build-web-demo.py from web/: %s -->" % stamp, 1)

    # 8. Safety checks on the output.
    problems = []
    if re.search(r'<(script|link)[^>]+(src|href)="(?!data:)', html):
        problems.append("external script/link reference remains")
    if len(re.findall(r"</script\s*>", html, flags=re.IGNORECASE)) != 2:
        problems.append("unexpected number of </script> closings")
    if len(re.findall(r"</style\s*>", html, flags=re.IGNORECASE)) != 1:
        problems.append("unexpected number of </style> closings")
    for bad in ("nom" + "inal", "kes" + "trel"):
        if bad in html.lower():
            problems.append("forbidden legacy name found in output")
    if problems:
        sys.exit("build-web-demo: " + "; ".join(problems))

    with open(OUT, "w", encoding="utf-8") as f:
        f.write(html)
    size = os.path.getsize(OUT)
    print("wrote %s (%d bytes, %.1f KB)" % (OUT, size, size / 1024.0))
    for n in notes:
        print("  - " + n)


if __name__ == "__main__":
    main()
