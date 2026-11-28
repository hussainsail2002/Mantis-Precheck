"""Turn docs/USER_GUIDE.md into one self-contained HTML file (images embedded).

Usage: python scripts/make_user_guide_html.py   (needs: pip install markdown)
"""
import base64
import pathlib
import re

import markdown

root = pathlib.Path(__file__).resolve().parent.parent
docs = root / "docs"
md = (docs / "USER_GUIDE.md").read_text(encoding="utf-8")
body = markdown.markdown(md, extensions=["tables", "fenced_code"])


def embed(m):
    src = m.group(1)
    data = base64.b64encode((docs / src).read_bytes()).decode()
    return f'src="data:image/png;base64,{data}"'


body = re.sub(r'src="(images/[^"]+\.png)"', embed, body)
icon = base64.b64encode((docs / "images" / "icon.png").read_bytes()).decode()
html = f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Mantis Pre-Check user guide</title>
<link rel="icon" href="data:image/png;base64,{icon}">
<style>
body{{margin:0;background:#EEF1F4;color:#17202A;font:15px/1.6 "Segoe UI",system-ui,sans-serif}}
main{{max-width:960px;margin:0 auto;padding:32px 40px 64px;background:#fff;min-height:100vh;box-sizing:border-box}}
h1{{font-size:30px;margin-top:0}} h2{{margin-top:2em;padding-bottom:4px;border-bottom:1px solid #D3DAE1}} h3{{margin-top:1.6em}}
a{{color:#1F5FBF}} img{{max-width:100%;border:1px solid #D3DAE1;border-radius:8px;margin:8px 0}}
code{{font-family:Consolas,monospace;background:#F5F7F9;padding:1px 4px;border-radius:4px}}
pre{{background:#F5F7F9;border:1px solid #D3DAE1;border-radius:8px;padding:12px;overflow-x:auto}} pre code{{padding:0}}
table{{border-collapse:collapse}} th,td{{border:1px solid #D3DAE1;padding:6px 10px;text-align:left}} th{{background:#F5F7F9}}
</style></head>
<body><main>{body}</main></body></html>
"""
(docs / "USER_GUIDE.html").write_text(html, encoding="utf-8")
print("wrote", docs / "USER_GUIDE.html", len(html) // 1024, "KB")
