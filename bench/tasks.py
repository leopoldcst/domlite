#!/usr/bin/env python3
"""Tâches complexes sur de vrais sites, chacune en UN appel `act` de domlite, résultat vérifié.

Usage : python3 bench/tasks.py [--runs N]    (domlite doit être compilé en release)
Sites publics prévus pour les tests d'automatisation, sans compte ni mot de passe.
"""
import argparse, json, os, statistics, subprocess, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PORT = 7940

TASKS = [
    ("Pagination : tous les livres « Mystery » (2 pages)",
     ["goto https://books.toscrape.com/", 'click "Mystery"', 'pages "next" 10'],
     ["32 items", "Sharp Objects", "1st to Die"]),
    ("Hacker News : 3 pages d'articles",
     ["goto https://news.ycombinator.com/", 'pages "More" 3'],
     ["3 vue(s)", "points"]),
    ("App React (TodoMVC) : 3 tâches, en cocher une, filtre « Active »",
     ["goto https://todomvc.com/examples/react/dist/",
      'fill "What needs to be done?" Acheter du pain', "press Enter",
      'fill "What needs to be done?" Appeler Marc', "press Enter",
      'fill "What needs to be done?" Réserver le train', "press Enter",
      'check "Appeler Marc"', 'click "Active"', "text 200"],
     ["Acheter du pain", "Réserver le train", "!Appeler Marc"]),
    ("Chargement lent (spinner + 5 s)",
     ["goto https://the-internet.herokuapp.com/dynamic_loading/2", 'click "Start"', "text 300"],
     ["Hello World!"]),
    ("Contrôles dynamiques : activer le champ puis le remplir",
     ["goto https://the-internet.herokuapp.com/dynamic_controls", 'click "Enable"',
      'fill "champ" bonjour', "text 400"],
     ["It's enabled!"]),
    ("Alertes JS : alert, confirm, prompt",
     ["goto https://the-internet.herokuapp.com/javascript_alerts", 'click "Click for JS Alert"',
      'click "Click for JS Confirm"', 'click "Click for JS Prompt"'],
     ["I am a JS Alert", "I am a JS Confirm", "I am a JS prompt"]),
    ("Tableau : trier par « Due » (en-tête sans lien)",
     ["goto https://the-internet.herokuapp.com/tables", 'click "Due"'],
     ["Conway"]),
    ("Cadres imbriqués : lire les 4 cadres",
     ["goto https://the-internet.herokuapp.com/nested_frames", "text 300"],
     ["LEFT", "MIDDLE", "RIGHT", "BOTTOM"]),
    ("Liste déroulante + cases à cocher",
     ["goto https://the-internet.herokuapp.com/dropdown", 'select "Dropdown List" Option 2',
      "goto https://the-internet.herokuapp.com/checkboxes", 'check "checkbox 1"'],
     ["Option 2", "[x]"]),
    ("Wikipédia : recherche, puis suivre un lien de l'article et lire",
     ["goto https://fr.wikipedia.org/wiki/Wikip%C3%A9dia:Accueil_principal",
      'fill "Rechercher sur Wikipédia" Rust (langage)', "press Enter", 'click "Mozilla"', "text 600"],
     ["Mozilla"]),
]


def call(tool, args):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/{tool}?format=text", data=json.dumps(args).encode())
    t = time.perf_counter()
    with urllib.request.urlopen(req, timeout=120) as r:
        return r.read().decode(), time.perf_counter() - t


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--show", action="store_true", help="affiche la réponse du dernier essai")
    a = ap.parse_args()
    srv = subprocess.Popen([os.path.join(ROOT, "target/release/domlite"), "serve", "--port", str(PORT)],
                           stderr=subprocess.DEVNULL)
    time.sleep(0.6)
    rows = []
    try:
        call("goto", {"url": "about:blank"})
        for name, actions, checks in TASKS:
            times, ok, out = [], True, ""
            for k in range(a.runs + 1):  # 1er essai = chauffe (DNS, connexions)
                out, d = call("act", {"actions": actions})
                # « !texte » : doit être absent (ex. tâche cochée masquée par le filtre)
                after = out.split("\n# ", 1)[-1] if "\n# " in out else out
                good = all((c[1:] not in after) if c.startswith("!") else (c in out) for c in checks)
                ok &= good
                if k:
                    times.append(d)
            ms = statistics.median(times) * 1000
            rows.append((name, len(actions), ms, len(out), ok))
            print(f"{'✓' if ok else '✗'} {name:66} {len(actions):2} actions · 1 appel · {ms:6.0f} ms · {len(out):5} car.", flush=True)
            if a.show or not ok:
                print("   " + out[:1500].replace("\n", "\n   "))
    finally:
        srv.terminate()
    n_ok = sum(r[4] for r in rows)
    print(f"\n{n_ok}/{len(rows)} tâches réussies, chacune en 1 appel. Médiane de {a.runs} essais après une chauffe.")


if __name__ == "__main__":
    main()
