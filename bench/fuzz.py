"""Test différentiel aléatoire de domlite.
Usage : python3 bench/fuzz.py [binaire] [épisodes_par_page] [graine]   (PAGES="url…" CHAIN=3 : autres pages, appels enchaînés)
Pour chaque page : goto, puis 1–4 actions tirées au hasard parmi les éléments de l'index, en un appel `act`.
Vérifie :
  A. index tenu par les diffs (cache) == index rescanné (refresh=true)   [cohérence du diff]
  B. fill « ✓ » ⇒ la valeur de l'élément dans l'index rescanné est le texte saisi (ou la valeur retenue annoncée)
  C. check « ✓ » ⇒ l'index rescanné montre la case cochée
  D. aucune erreur interne (TypeError, undefined, CDP…) dans les réponses
  E. réponse en < 6 s (pages locales)
"""
import functools, http.server, json, os, random, re, subprocess, sys, threading, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "demo")
WEB, API = 8795, 7993
B = f"http://127.0.0.1:{WEB}/"
PAGES = ["index.html", "page2.html", "spa.html", "api.html"] + ["pieges/" + p for p in
         ["forms.html", "labels.html", "shadow.html", "frame.html", "diff.html", "dialogs.html", "keys.html",
          "dsd.html", "nav.html", "p2.html", "undo.html", "busy.html"]]
INTERNAL = re.compile(r"TypeError|ReferenceError|is not a function|Cannot read prop|undefined is|null is not|"
                      r"Protocol error|Internal error|panicked|-32\d{3}|\[object Object\]|NaN")


class Q(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
    def end_headers(self):
        self.send_header("Cache-Control", "no-store"); super().end_headers()
    def do_GET(self):
        if self.path.startswith("/slow"):
            time.sleep(0.1); body = b"lent"
            self.send_response(200); self.send_header("Content-Type", "text/plain"); self.send_header("Content-Length", str(len(body)))
            self.end_headers(); self.wfile.write(body); return
        return super().do_GET()


def call(tool, args=None, timeout=60):
    req = urllib.request.Request(f"http://127.0.0.1:{API}/{tool}?format=text", data=json.dumps(args or {}).encode())
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.read().decode()
    except urllib.error.HTTPError as e:
        return e.read().decode()


def body(ix):
    """Index sans en-tête de comptage ni pied (temps, ressources)."""
    lines = [l for l in ix.splitlines() if not re.match(r"^\(\d+ éléments", l)]
    return "\n".join(lines[2:]).strip()


ELEM = re.compile(r"\[(\d+)\] ([a-z:]+)(?: \"((?:[^\"\\]|\\.)*)\")?")


def elems(ix):
    out = {}
    for m in ELEM.finditer(ix):
        out[int(m.group(1))] = (m.group(2), m.group(3) or "")
    for m in re.finditer(r"\[(\d+)\] (?![a-z:]+ \")", ix):  # éléments en liste (liens, items)
        out.setdefault(int(m.group(1)), ("link", ""))
    return out


def rand_text(r):
    alpha = "abcdeéà XYZ 0123-_'"
    return "".join(r.choice(alpha) for _ in range(r.randint(1, 14))).strip() or "x"


def line_of(ix, i):
    for l in ix.splitlines():
        if re.search(rf"\[{i}\] ", l):
            seg = l[l.index(f"[{i}] "):]
            nxt = re.search(r" · \[\d+\] | \[\d+\] ", seg[4:])
            return seg[: nxt.start() + 4] if nxt else seg
    return ""


def main():
    binp = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "target", "release", "domlite")
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 10
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    r = random.Random(seed)
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", WEB), functools.partial(Q, directory=ROOT))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    dl = subprocess.Popen([binp, "serve", "--port", str(API)], stderr=subprocess.DEVNULL)
    time.sleep(1.2)
    fails, total = [], 0
    try:
        pages = os.environ["PAGES"].split() if os.environ.get("PAGES") else PAGES
        chain = int(os.environ.get("CHAIN", "1"))
        for page in pages:
            for ep in range(n):
              g = call("goto", {"url": page if "://" in page else B + page})
              for step in range(chain):
                total += 1
                if step:
                    g = call("index", {"limit": 100000})
                el = elems(g)
                if not el:
                    continue
                acts, plan = [], []
                for _ in range(r.randint(1, 4)):
                    i = r.choice(list(el))
                    role, lab = el[i]
                    k = r.random()
                    opts = re.search(rf"\[{i}\] select [^\n]*?\{{([^}}]*)\}}", g)
                    if role == "select" and opts:
                        v = r.choice(opts.group(1).split("|")); acts.append(f'select {i} "{v}"'); plan.append(("select", i, v))
                    elif (role.startswith("input") or role in ("textarea", "textbox", "combobox", "searchbox", "slider")) and k < 0.85:
                        if role == "slider":
                            v = str(r.randint(-3, 15)); acts.append(f"fill {i} {v}"); plan.append(("fill", i, v))
                        else:
                            v = rand_text(r); acts.append(f'fill {i} "{v}"'); plan.append(("fill", i, v))
                    elif role in ("checkbox", "radio", "switch"):
                        acts.append(f"check {i}"); plan.append(("check", i, role))
                    elif k < 0.08:
                        acts.append(r.choice(["press Tab", "press Escape", "scroll down", "press Enter"])); plan.append(("key",))
                    else:
                        acts.append(f"click {i}"); plan.append(("click", i))
                t = time.perf_counter()
                out = call("act", {"actions": acts})
                ms = (time.perf_counter() - t) * 1000
                cached = call("index", {"limit": 100000})
                fresh = call("index", {"limit": 100000, "refresh": True})
                probs = []
                navigated = "navigation" in out or "# " in out.split("\n", 3)[-1][:0]
                if body(cached) != body(fresh):
                    a, b = body(cached).splitlines(), body(fresh).splitlines()
                    d = [f"- {x}" for x in a if x not in b][:4] + [f"+ {x}" for x in b if x not in a][:4]
                    probs.append("A cache≠rescan:\n      " + "\n      ".join(d))
                ok_all = out.startswith("✓")
                if ok_all and "page largement modifiée" not in out and "navigation" not in out.split("\n")[0]:
                    last = {}
                    for j, p in enumerate(plan):
                        if p[0] in ("fill", "select", "check") or p[0] == "click":
                            last[p[1]] = j
                    for j, p in enumerate(plan):
                        if len(p) > 1 and last.get(p[1]) != j:
                            continue
                        if p[0] == "fill":
                            ln = line_of(fresh, p[1])
                            if not ln:
                                continue
                            kept = re.findall(rf'fill {p[1]} [^\n]*→ "valeur retenue : ([^\n]*)"', out)
                            exp = [p[2], p[2][:60]] + ([kept[-1]] if kept else [])
                            if "] textarea " in ln or "] textbox " in ln:  # multiligne / éditable : espaces compactés à l'affichage
                                exp.append(" ".join(p[2].split()))
                            if "input:password" in ln:
                                exp.append("••••")
                            if kept and kept[-1] == "" and not re.search(r'= "', ln):
                                continue
                            if not any(f"= {json.dumps(e, ensure_ascii=False)}" in ln or f'"{e}"' in ln.split('"', 2)[-1] or f"= {e}" in ln for e in exp):
                                probs.append(f"B fill {p[1]} {p[2]!r} non reflété : {ln[:140]}")
                        if p[0] == "select":
                            ln = line_of(fresh, p[1])
                            if ln and f'= "{p[2]}"' not in ln and "{" in ln and not re.search(r"\[\d+\] select \"[^\"]*\" \{", ln):
                                probs.append(f"B select {p[1]} {p[2]!r} non reflété : {ln[:140]}")
                        if p[0] == "check" and p[2] == "radio" and any(q[0] == "check" and q[2] == "radio" for q in plan[j + 1:]):
                            continue  # un autre bouton radio coché ensuite (même groupe possible) le décoche
                        if p[0] == "check":
                            ln = line_of(fresh, p[1])
                            if ln and "[x]" not in ln:
                                probs.append(f"C check {p[1]} non reflété : {ln[:140]}")
                for txt in (out, cached, fresh):
                    m = INTERNAL.search(txt)
                    if m:
                        probs.append(f"D erreur interne « {m.group(0)} » : {txt[max(0, m.start() - 120): m.end() + 60]!r}")
                        break
                if ms > 6000:
                    probs.append(f"E lent : {ms:.0f} ms")
                if probs:
                    fails.append((page, acts, out, probs))
                    print(f"✗ {page} {acts}\n   act : {out[:300]!r}")
                    for p in probs:
                        print("   " + p)
                    sys.stdout.flush()
    finally:
        dl.terminate(); srv.shutdown()
    print(f"\n{total - len(fails)}/{total} épisodes sans écart (graine {seed})")


main()
