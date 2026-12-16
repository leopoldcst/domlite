#!/usr/bin/env python3
"""Benchmark domlite v1 (ancienne version) vs v2 : temps d'exécution, nombre d'appels, caractères renvoyés.
Usage : python3 bench/compare.py <binaire_v1> <binaire_v2>   (sert demo/ sur 127.0.0.1:8766)"""
import json, statistics, subprocess, sys, time, urllib.request, os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUNS = 5
DEMO = "http://localhost:8766/index.html"
WIKI_HOME = "https://fr.wikipedia.org/wiki/Wikip%C3%A9dia:Accueil_principal"
ARTICLES = [f"https://fr.wikipedia.org/wiki/{a}" for a in
            ["Rust_(langage)", "Go_(langage)", "Zig_(langage)", "C%2B%2B", "Python_(langage)"]]

def call(port, tool, args):
    req = urllib.request.Request(f"http://127.0.0.1:{port}/{tool}?format=text", data=json.dumps(args).encode())
    t = time.perf_counter()
    with urllib.request.urlopen(req, timeout=60) as r:
        body = r.read().decode()
    return body, time.perf_counter() - t

def ident(view, label):
    """Id d'un élément dans un index (ce que ferait l'IA en lisant la réponse)."""
    for line in view.splitlines():
        if label in line and line.lstrip("+~ ").startswith("["):
            return line.lstrip("+~ ").split("]")[0][1:]
    raise RuntimeError(f"élément « {label} » introuvable")

# Chaque scénario renvoie (liste de (réponse, durée)), et le texte final pour vérification.
def s1_v1(p):
    g = call(p, "goto", {"url": DEMO})
    v = g[0]
    acts = [f"fill {ident(v,'Rechercher un produit')} chaussures", f"select {ident(v,'Catégorie')} Livres",
            f"check {ident(v,'En stock')}", f"click {ident(v,'Appliquer les filtres')}"]
    a = call(p, "act", {"actions": acts})
    return [g, a]

def s1_v2(p):
    return [call(p, "act", {"actions": [f"goto {DEMO}", 'fill "Rechercher" chaussures', 'select "Catégorie" Livres',
                                         'check "En stock"', 'click "Appliquer les filtres"']})]

def s2_v1(p):
    g = call(p, "goto", {"url": WIKI_HOME})
    i = ident(g[0], "Rechercher sur Wikipédia")
    a = call(p, "act", {"actions": [f"fill {i} Rust (langage)", f"press {i} Enter"]})
    t = call(p, "text", {"max": 1500})
    return [g, a, t]

def s2_v2(p):
    return [call(p, "act", {"actions": [f"goto {WIKI_HOME}", 'fill "Rechercher sur Wikipédia" Rust (langage)',
                                         "press Enter", "text 1500"]})]

def s3_v1(p):
    out = []
    for u in ARTICLES:
        out.append(call(p, "goto", {"url": u}))
        out.append(call(p, "text", {"max": 1500}))
    return out

def s3_v2(p):
    return [call(p, "read", {"urls": ARTICLES, "max": 1500})]

def s4_v1(p):
    g = call(p, "goto", {"url": DEMO})
    a = call(p, "act", {"actions": [f"click {ident(g[0], 'Menu')}"]})
    b = call(p, "act", {"actions": [f"click {ident(a[0], 'Nouveautés')}"]})
    c = call(p, "act", {"actions": [f"click {ident(b[0], 'Obtenir le code')}"]})
    return [g, a, b, c]

def s4_v2(p):
    return [call(p, "act", {"actions": [f"goto {DEMO}", 'click "Menu"', 'click "Nouveautés"', 'click "Obtenir le code"']})]

API = "http://localhost:8766/api.html"
def s5_v1(p):
    g = call(p, "goto", {"url": API})
    a = call(p, "act", {"actions": [f"click {ident(g[0], 'Charger les produits')}"]})
    t = call(p, "text", {"max": 1500})
    return [g, a, t]

def s5_v2(p):
    return [call(p, "act", {"actions": [f"goto {API}", 'click "Charger les produits"', "text 1500"]})]

CHECKS = {"S4": ["PROMO20"], "S5": ["Produit 1 — 9.9 €\nProduit 2 — 10.9 €"],"S1": ["chaussures n°1", "chaussures n°3"], "S2": ["langage de programmation compilé"],
          "S3": ["Rust", "Go (langage)", "Zig", "C++", "Python"]}
SCEN = [("S1", "Boutique démo : recherche + 3 filtres + résultats", s1_v1, s1_v2),
        ("S2", "Wikipédia : recherche depuis l'accueil + lecture", s2_v1, s2_v2),
        ("S3", "Lire 5 articles Wikipédia", s3_v1, s3_v2),
        ("S4", "Démo : menu → page Nouveautés → obtenir le code", s4_v1, s4_v2),
        ("S5", "Page dynamique : charger les produits + lire", s5_v1, s5_v2)]

def run(binary, port, which):
    srv = subprocess.Popen([binary, "serve", "--port", str(port)], stderr=subprocess.DEVNULL)
    time.sleep(0.6)
    call(port, "goto", {"url": "about:blank"})  # Chromium démarré, hors mesure
    res = {}
    try:
        for key, _, f1, f2 in SCEN:
            f = f1 if which == "v1" else f2
            f(port)  # chauffe (cache DNS / connexions), hors mesure
            times, chars, calls, ok = [], 0, 0, True
            for _ in range(RUNS):
                steps = f(port)
                times.append(sum(d for _, d in steps))
                calls = len(steps)
                chars = sum(len(b) for b, _ in steps)
                # v1 : le texte de S1 n'existe que dans les ‹contextes› ; on vérifie la réponse finale complète
                full = "\n".join(b for b, _ in steps)
                ok &= all(c in full for c in CHECKS[key])
            res[key] = dict(ms=statistics.median(times) * 1000, best=min(times) * 1000, calls=calls, chars=chars, ok=ok)
    finally:
        srv.terminate()
    return res

if __name__ == "__main__":
    v1, v2 = sys.argv[1], sys.argv[2]
    http = subprocess.Popen([sys.executable, "-m", "http.server", "8766", "--bind", "127.0.0.1", "--directory",
                             os.path.join(ROOT, "demo")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        r1, r2 = run(v1, 7901, "v1"), run(v2, 7902, "v2")
    finally:
        http.terminate()
    L = 2.0  # latence d'un aller-retour du modèle (s), hypothèse prudente
    print(f"{'':4}{'scénario':52}{'exéc. v1':>10}{'exéc. v2':>10}{'gain':>7}{'appels':>9}{'caractères':>16}{'total estimé*':>20}{'gain':>7}  ok")
    for key, name, _, _ in SCEN:
        a, b = r1[key], r2[key]
        t1, t2 = a["calls"] * L + a["ms"] / 1000, b["calls"] * L + b["ms"] / 1000
        print(f"{key:4}{name:52}{a['ms']:8.0f}ms{b['ms']:8.0f}ms{a['ms']/b['ms']:6.1f}×{a['calls']:4} → {b['calls']:<2}"
              f"{a['chars']:7} → {b['chars']:<6}{t1:8.1f}s → {t2:5.1f}s{t1/t2:6.1f}×  {'✓' if a['ok'] and b['ok'] else '✗'}{'' if a['ok'] else ' (v1 ✗)'}{'' if b['ok'] else ' (v2 ✗)'}")
    def curl(u):
        out = subprocess.run(["curl", "-s", "-o", "/dev/null", "-L", "--compressed", "-w", "%{time_total}", u], capture_output=True, text=True).stdout
        return float(out or 0)
    floor2 = statistics.median([curl(WIKI_HOME) + curl("https://fr.wikipedia.org/w/index.php?search=Rust+%28langage%29") for _ in range(3)])
    floor3 = statistics.median([max(curl(u) for u in ARTICLES) for _ in range(3)])
    print(f"\nPlancher réseau (curl, sans navigateur) : S2 {floor2*1000:.0f} ms (accueil + recherche) · S3 {floor3*1000:.0f} ms (article le plus lent)")
    for key, fl in (("S2", floor2), ("S3", floor3)):
        a, b = r1[key]["ms"] - fl * 1000, r2[key]["ms"] - fl * 1000
        print(f"  {key} temps au-dessus du réseau : v1 {a:.0f} ms → v2 {max(b, 1):.0f} ms")
    print(f"\n* total estimé = exécution + appels × {L:.0f} s (aller-retour du modèle). Médiane de {RUNS} essais après une chauffe.")
