#!/usr/bin/env python3
"""Tâche répétée sur une liste de valeurs : une tâche par appel du modèle, ou toute la liste en un appel
(`act` avec `args`). Temps total estimé = exécution + appels × 2 s (aller-retour du modèle).

Usage : python3 bench/repeat.py [--runs N]      (sert demo/ sur 127.0.0.1:8766)
"""
import argparse, json, os, statistics, subprocess, sys, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PORT, L = 7990, 2.0
PRODUCTS = ["chaussures", "pulls", "vestes", "sacs", "montres", "lunettes", "ceintures", "gants", "écharpes", "chapeaux"]
CATS = ["Travel", "Mystery", "Poetry", "Humor", "Science"]

R1 = dict(
    name="R1 Boutique démo : recherche + filtre pour 10 produits",
    actions=["goto http://localhost:8766/index.html", 'fill "Rechercher" {p}', 'select "Catégorie" Livres',
             'click "Appliquer les filtres"', "items"],
    sets=[{"p": p} for p in PRODUCTS], check="{p} n°1",
    # v1 (mesuré plus haut dans BENCHMARK.md) : 2 appels par tâche (goto puis act avec les ids), ~550 ms d'exécution.
    v1=dict(calls=2, ms=550),
)
R2 = dict(
    name="R2 books.toscrape : livres de 5 catégories",
    actions=["goto https://books.toscrape.com/", 'click "{c}"', "items"],
    sets=[{"c": c} for c in CATS], check="items (",
    v1=None,
)


def call(tool, args):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/{tool}?format=text", data=json.dumps(args).encode())
    t = time.perf_counter()
    try:
        with urllib.request.urlopen(req, timeout=300) as r:
            return r.read().decode(), time.perf_counter() - t
    except urllib.error.HTTPError as e:  # erreur du moteur (navigation échouée…) : comptée comme échec, message gardé
        body = e.read().decode()
        print(f"  ! {tool} : HTTP {e.code} {body[:200]}")
        return body, time.perf_counter() - t


def bind(actions, s):
    out = []
    for a in actions:
        for k, v in s.items():
            a = a.replace("{" + k + "}", v)
        out.append(a)
    return out


def one_per_call(t):
    tot, ok = 0.0, True
    for s in t["sets"]:
        out, d = call("act", {"actions": bind(t["actions"], s)})
        tot += d
        ok &= out.startswith("✓") and bind([t["check"]], s)[0] in out
    return tot, len(t["sets"]), ok


def list_in_one(t):
    out, d = call("act", {"actions": t["actions"], "args": t["sets"], "check": t["check"]})
    n = len(t["sets"])
    return d, 1, f"{n}/{n} réussies" in out.splitlines()[0]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=3)
    a = ap.parse_args()
    http = subprocess.Popen([sys.executable, "-m", "http.server", "8766", "--bind", "127.0.0.1", "--directory",
                             os.path.join(ROOT, "demo")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    srv = subprocess.Popen([os.path.join(ROOT, "target/release/domlite"), "serve", "--port", str(PORT)], stderr=subprocess.DEVNULL)
    time.sleep(0.6)
    try:
        call("goto", {"url": "about:blank"})
        for t in (R1, R2):
            print(f"\n{t['name']}")
            res = {}
            for label, fn in (("1 tâche par appel", one_per_call), ("liste en 1 appel", list_in_one)):
                fn(t)  # chauffe
                runs = [fn(t) for _ in range(a.runs)]
                ms = statistics.median(r[0] for r in runs) * 1000
                calls, ok = runs[0][1], all(r[2] for r in runs)
                res[label] = (ms, calls)
                print(f"  {label:20} {calls:3} appels · exécution {ms:6.0f} ms · total estimé {calls * L + ms / 1000:5.1f} s · {'✓' if ok else '✗'}")
            if t["v1"]:
                n = len(t["sets"])
                v1 = n * (t["v1"]["calls"] * L + t["v1"]["ms"] / 1000)
                print(f"  {'v1 (avant)':20} {n * t['v1']['calls']:3} appels · exécution {n * t['v1']['ms']:6.0f} ms · total estimé {v1:5.1f} s")
                ms, calls = res["liste en 1 appel"]
                print(f"  → gain sur le temps total vs v1 : ×{v1 / (calls * L + ms / 1000):.1f}")
            ms1, c1 = res["1 tâche par appel"]
            ms2, c2 = res["liste en 1 appel"]
            print(f"  → gain vs 1 tâche par appel (v2) : ×{(c1 * L + ms1 / 1000) / (c2 * L + ms2 / 1000):.1f}")
    finally:
        srv.terminate()
        http.terminate()


if __name__ == "__main__":
    main()
