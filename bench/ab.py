#!/usr/bin/env python3
"""A/B de deux binaires domlite dans le même mode (tâche entière en 1 appel), passages alternés, résultat vérifié.

Usage : python3 bench/ab.py <binaire_A> <binaire_B> [--rounds N] [--sites]
  - S1–S5 de compare.py (sert demo/ sur 127.0.0.1:8766) ;
  - G1 : 7 actions par libellé sur un gros article (1 036 éléments), page déjà ouverte ;
    on relève aussi le temps JS du moteur dans la trace (actions + scan), moins bruité que le total ;
  - --sites : `goto` sur des sites chargés en traqueurs / faux indicateurs de chargement (nombre d'éléments comparé).
"""
import argparse, json, os, re, statistics, subprocess, sys, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "bench"))
import compare as C  # noqa: E402

BIG_URL = "https://fr.wikipedia.org/wiki/Rust_(langage)"
BIG_ACTS = ['fill "Rechercher sur Wikipédia" alpha', 'check "Standard"', 'fill "Rechercher sur Wikipédia" beta',
            'hover "Mozilla"', 'fill "Rechercher sur Wikipédia" gamma', 'click "Large"', "press Escape"]
SITES = ["https://www.lemonde.fr/", "https://www.lefigaro.fr/", "https://www.allocine.fr/", "https://www.marmiton.org/",
         "https://www.leparisien.fr/", "https://www.ikea.com/fr/fr/", "https://www.bbc.com/news"]


def call(port, tool, args):
    req = urllib.request.Request(f"http://127.0.0.1:{port}/{tool}?format=text", data=json.dumps(args).encode())
    t = time.perf_counter()
    with urllib.request.urlopen(req, timeout=60) as r:
        body = r.read().decode()
    return body, (time.perf_counter() - t) * 1000


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("a"); ap.add_argument("b")
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--sites", action="store_true")
    o = ap.parse_args()
    http = subprocess.Popen([sys.executable, "-m", "http.server", "8766", "--bind", "127.0.0.1", "--directory",
                             os.path.join(ROOT, "demo")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    srv = {}
    for k, b, p in (("A", o.a, 7911), ("B", o.b, 7912)):
        log = os.path.join("/tmp", f"domlite-ab-{os.getpid()}-{k}.log")
        open(log, "w").close()
        srv[k] = (subprocess.Popen([b, "serve", "--port", str(p)], stderr=open(log, "ab"),
                                   env={**os.environ, "DOMLITE_TRACE": "1"}), p, log)
    time.sleep(0.8)
    order = lambda r: ("A", "B") if r % 2 == 0 else ("B", "A")
    try:
        for k in srv:
            call(srv[k][1], "goto", {"url": "about:blank"})
        print(f"{'':4}{'scénario':46}{'A':>10}{'B':>10}{'A/B':>7}  ok")
        for key, name, _, f in C.SCEN:
            res = {"A": [], "B": []}
            ok = {"A": True, "B": True}
            for k in srv:
                f(srv[k][1])  # chauffe
            for r in range(o.rounds):
                for k in order(r):
                    for _ in range(2):
                        steps = f(srv[k][1])
                        full = "\n".join(b for b, _ in steps)
                        ok[k] &= all(c in full for c in C.CHECKS[key])
                        res[k].append(sum(d for _, d in steps) * 1000)
            a, b = statistics.median(res["A"]), statistics.median(res["B"])
            print(f"{key:4}{name[:46]:46}{a:8.0f}ms{b:8.0f}ms{a / b:6.2f}×  {'✓' if ok['A'] else '✗'}{'✓' if ok['B'] else '✗'}")

        # G1 : gros article, actions par libellé.
        res = {"A": [], "B": []}; eng = {"A": [], "B": []}; tgt = {}
        for k in srv:
            call(srv[k][1], "goto", {"url": BIG_URL})
        for r in range(2 * o.rounds):
            for k in order(r):
                p, log = srv[k][1], srv[k][2]
                call(p, "goto", {"url": BIG_URL})
                pos = os.path.getsize(log)
                body, d = call(p, "act", {"actions": BIG_ACTS})
                time.sleep(0.05)
                tr = open(log, "rb").read()[pos:].decode("utf-8", "replace")
                js = sum(float(x) for x in re.findall(r"run \S+ → js \[.*?\] · aller [\d.]+ · js ([\d.]+)", tr))
                js += sum(float(x) for x in re.findall(r"observe : .*?js ([\d.]+) ms", tr))
                res[k].append(d); eng[k].append(js)
                tgt[k] = [re.sub(r"→ \[\d+\]", "", l) for l in body.splitlines() if l.startswith("  ")]
        a, b = statistics.median(res["A"]), statistics.median(res["B"])
        ea, eb = statistics.median(eng["A"]), statistics.median(eng["B"])
        print(f"{'G1':4}{'Gros article : 7 actions par libellé':46}{a:8.0f}ms{b:8.0f}ms{a / b:6.2f}×  "
              f"{'✓' if tgt['A'] == tgt['B'] else '✗ cibles différentes'}  (JS moteur {ea:.0f} → {eb:.0f} ms)")

        if o.sites:
            print(f"\n{'goto':46}{'A':>10}{'B':>10}{'A/B':>7}  éléments A | B")
            for u in SITES:
                res = {"A": [], "B": []}; n = {"A": [], "B": []}
                for k in srv:
                    call(srv[k][1], "goto", {"url": u})
                for r in range(4):
                    for k in order(r):
                        body, d = call(srv[k][1], "goto", {"url": u})
                        m = re.search(r"\((\d+) éléments", body)
                        res[k].append(d); n[k].append(int(m.group(1)) if m else -1)
                a, b = statistics.median(res["A"]), statistics.median(res["B"])
                print(f"{u[:46]:46}{a:8.0f}ms{b:8.0f}ms{a / b:6.2f}×  {n['A']} | {n['B']}")
    finally:
        for k in srv:
            srv[k][0].terminate()
            os.remove(srv[k][2])
        http.terminate()


if __name__ == "__main__":
    main()
