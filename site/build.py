#!/usr/bin/env python3
"""Build the website into site/public/.

    python3 site/build.py            # the pages and the pictures
    python3 site/tools/art.py        # redraw the illustrations first, when the look has changed

The landing page is hand-written (site/index.html). The guide, the limits, the agent guide and the
changelog are the repository's own Markdown files, turned into pages with the same header and footer, so
the website and the documents cannot disagree. Only the standard library is used.
"""
import html
import os
import re
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.path.join(HERE, "public")
REPO = "https://github.com/DzmitryGB/oximaroon"

# Markdown file (relative to the repository) -> page, title.
PAGES = {
    "docs/user-guide.md": ("guide.html", "User guide"),
    "docs/agent-api.md": ("agent-api.html", "Working with an AI agent"),
    "docs/known-limitations.md": ("known-limitations.html", "Known limitations"),
    "CHANGELOG.md": ("changelog.html", "Changelog"),
}


def version():
    with open(os.path.join(ROOT, "Cargo.toml")) as f:
        m = re.search(r'^version\s*=\s*"([^"]+)"', f.read(), re.M)
    return m.group(1)


def slug(text):
    text = re.sub(r"<[^>]+>", "", text).lower()
    text = re.sub(r"[^\w\- ]", "", text)
    return text.strip().replace(" ", "-")


def link_target(href, source):
    """Where a link in a repository document goes on the website."""
    if re.match(r"^(https?:|mailto:|#)", href):
        return href
    path, _, frag = href.partition("#")
    full = os.path.normpath(os.path.join(os.path.dirname(source), path))
    if full in PAGES:
        return PAGES[full][0] + ("#" + frag if frag else "")
    return f"{REPO}/blob/main/{full}" + ("#" + frag if frag else "")


def inline(text, source):
    parts = re.split(r"(`[^`]+`)", text)
    out = []
    for part in parts:
        if part.startswith("`") and part.endswith("`") and len(part) > 1:
            out.append("<code>" + html.escape(part[1:-1], quote=False) + "</code>")
            continue
        s = html.escape(part, quote=False)
        s = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", s)
        s = re.sub(r"(?<![\w*])\*([^*\s][^*]*)\*(?![\w*])", r"<em>\1</em>", s)
        s = re.sub(r"!\[([^\]]*)\]\(([^)]+)\)", lambda m: f'<img src="{m.group(2)}" alt="{m.group(1)}">', s)
        def link(m):
            target = link_target(html.unescape(m.group(2)), source)
            label = m.group(1)
            for name, title in PAGES.values():
                if label.endswith(".md") and target.split("#")[0] == name:
                    label = title[0].lower() + title[1:]   # "known-limitations.md" reads as "known limitations"
            return f'<a href="{html.escape(target)}">{label}</a>'

        s = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", link, s)
        out.append(s)
    return "".join(out)


def table(rows, source):
    def cells(line):
        line = line.strip().strip("|")
        return [c.strip() for c in re.split(r"(?<!\\)\|", line)]

    head = cells(rows[0])
    body = [cells(r) for r in rows[2:]]
    h = "<div class=\"table\"><table><thead><tr>" + "".join(f"<th>{inline(c, source)}</th>" for c in head)
    h += "</tr></thead><tbody>"
    for r in body:
        h += "<tr>" + "".join(f"<td>{inline(c.replace(chr(92) + '|', '|'), source)}</td>" for c in r) + "</tr>"
    return h + "</tbody></table></div>"


def markdown(src, source):
    lines = src.split("\n")
    out, i = [], 0
    item = re.compile(r"^(\s*)([-*]|\d+\.)\s+(.*)$")
    while i < len(lines):
        line = lines[i]
        if not line.strip():
            i += 1
        elif line.startswith("```"):
            lang = line[3:].strip()
            i += 1
            code = []
            while i < len(lines) and not lines[i].startswith("```"):
                code.append(lines[i])
                i += 1
            i += 1
            cls = f' class="language-{lang}"' if lang else ""
            out.append(f"<pre><code{cls}>" + html.escape("\n".join(code), quote=False) + "</code></pre>")
        elif re.match(r"^#{1,6} ", line):
            level = len(line) - len(line.lstrip("#"))
            text = line[level:].strip()
            body = inline(text, source)
            out.append(f'<h{level} id="{slug(body)}">{body}</h{level}>')
            i += 1
        elif line.lstrip().startswith("|"):
            rows = []
            while i < len(lines) and lines[i].lstrip().startswith("|"):
                rows.append(lines[i])
                i += 1
            out.append(table(rows, source))
        elif item.match(line):
            ordered = line.lstrip()[0].isdigit()
            items = []
            while i < len(lines) and lines[i].strip():
                m = item.match(lines[i])
                if m:
                    items.append([m.group(3)])
                elif lines[i].startswith(" ") and items:
                    items[-1].append(lines[i].strip())
                else:
                    break
                i += 1
            tag = "ol" if ordered else "ul"
            out.append(f"<{tag}>" + "".join(f"<li>{inline(' '.join(x), source)}</li>" for x in items) + f"</{tag}>")
        elif line.startswith("<"):
            block = []
            while i < len(lines) and lines[i].strip():
                block.append(lines[i])
                i += 1
            out.append("\n".join(block))
        else:
            para = []
            while i < len(lines) and lines[i].strip() and not re.match(r"^(#{1,6} |```|\|)", lines[i]) \
                    and not item.match(lines[i]):
                para.append(lines[i].strip())
                i += 1
            out.append(f"<p>{inline(' '.join(para), source)}</p>")
    return "\n".join(out)


def external_links_in_new_tab(page_html):
    """Links to other sites (GitHub and so on) open in a new tab; a file download stays where it is."""
    def fix(m):
        tag = m.group(0)
        if "target=" in tag or "/releases/download/" in tag:
            return tag
        return tag[:-1] + ' target="_blank" rel="noopener">'
    return re.sub(r'<a [^>]*href="https?://[^"]+"[^>]*>', fix, page_html)


def page(title, body, active, ver, wide=False):
    nav = [("index.html", "Home"), ("guide.html", "Guide"), ("agent-api.html", "AI agents"),
           ("known-limitations.html", "Limitations"), ("changelog.html", "Changelog")]
    links = "".join(f'<a href="{h}"{" aria-current=page" if h == active else ""}>{t}</a>' for h, t in nav)
    with open(os.path.join(HERE, "template.html")) as f:
        t = f.read()
    return external_links_in_new_tab(t.replace("{{title}}", html.escape(title)).replace("{{nav}}", links).replace("{{body}}", body)
             .replace("{{version}}", ver).replace("{{repo}}", REPO).replace("{{class}}", "wide" if wide else "doc"))


def main():
    ver = version()
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(os.path.join(OUT, "img"))
    for name in os.listdir(os.path.join(HERE, "img")):
        shutil.copy(os.path.join(HERE, "img", name), os.path.join(OUT, "img", name))
    for name in ("context-menu.png", "colour-wheel.png", "ai-agent.png"):
        shutil.copy(os.path.join(ROOT, "docs", "screenshots", name), os.path.join(OUT, "img", name))
    shutil.copy(os.path.join(ROOT, "assets", "logo", "xi.svg"), os.path.join(OUT, "img", "logo.svg"))
    shutil.copy(os.path.join(ROOT, "assets", "logo", "xi.svg"), os.path.join(OUT, "favicon.svg"))
    shutil.copy(os.path.join(HERE, "style.css"), os.path.join(OUT, "style.css"))
    for extra in ("robots.txt",):
        shutil.copy(os.path.join(HERE, extra), os.path.join(OUT, extra))

    with open(os.path.join(HERE, "index.html")) as f:
        index = f.read().replace("{{version}}", ver).replace("{{repo}}", REPO)
    with open(os.path.join(OUT, "index.html"), "w") as f:
        f.write(page("A fast 2D vector editor for Linux", index, "index.html", ver, wide=True))

    for source, (name, title) in PAGES.items():
        with open(os.path.join(ROOT, source)) as f:
            text = f.read()
        if source == "CHANGELOG.md":
            # What has not been released is in the repository's file only, not on the website.
            text = re.sub(r"^## Unreleased\n.*?(?=^## )", "", text, flags=re.M | re.S)
        body = markdown(text, source)
        with open(os.path.join(OUT, name), "w") as f:
            f.write(page(title, body, name, ver))
        print("wrote", name)
    print("wrote index.html; open", os.path.join(OUT, "index.html"))


if __name__ == "__main__":
    sys.exit(main())
