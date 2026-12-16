#!/usr/bin/env python3
"""Pages pièges (demo/pieges/) : chaque cas vérifie le résultat réel dans la page, pas seulement le « ✓ ».

Usage : python3 bench/pieges.py [binaire]     (par défaut target/release/domlite)
Couvre : navigation pendant un lot (synchrone, timer, formulaire), libellés ambigus, éléments désactivés ou
en lecture seule, formulaires, shadow DOM fermé, iframe, timers (avance, horloge de la page, annulation,
chaînes, rendu après réseau), touches nommées, dialogues, diff, erreurs de navigation.
"""
import http.server, json, os, sys, threading, time, urllib.parse, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PAGES = os.path.join(ROOT, "demo", "pieges")
WEB, API = 8791, 7951
B = f"http://127.0.0.1:{WEB}/"


class H(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k):
        super().__init__(*a, directory=PAGES, **k)

    def log_message(self, *a):
        pass

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def reply(self, code, ctype, body):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        if u.path == "/slow":
            time.sleep(int(urllib.parse.parse_qs(u.query).get("ms", ["500"])[0]) / 1000)
            return self.reply(200, "text/plain", b"lent")
        if u.path == "/404":
            return self.reply(404, "text/html", b"<title>Absent</title><h1>Not found</h1>")
        if u.path == "/json":
            return self.reply(200, "application/json", b'{"a":1}')
        if u.path == "/loop":
            self.send_response(302); self.send_header("Location", "/loop"); self.end_headers(); return
        if u.path == "/hang":
            time.sleep(40); return
        return super().do_GET()


def call(tool, args, timeout=90):
    req = urllib.request.Request(f"http://127.0.0.1:{API}/{tool}?format=text", data=json.dumps(args).encode())
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.read().decode()
    except urllib.error.HTTPError as e:
        return e.read().decode()


def act(*a):
    return call("act", {"actions": list(a)})


# (nom, page, actions, textes attendus dans la réponse, textes interdits)
CASES = [
    ("lien puis libellés sur la page 2", "nav.html", ['click "Aller page 2"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("location.href synchrone", "nav.html", ['click "Saut sync"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("navigation par un timer (0 ms)", "nav.html", ['click "Saut async"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("navigation par un timer (700 ms)", "nav.html", ['click "Saut lent"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("navigation puis id de l'ancienne page", "nav.html", ['click "Saut async"', "click 2"], ["1 action(s) non exécutée(s)"], ["✓ 2/2"]),
    ("formulaire GET", "nav.html", ['fill "Requête" abc', 'click "Envoyer"', "eval location.search"], ["?q=abc"], []),
    ("libellés ambigus", "labels.html", ['click "Supprimer"', 'click "Valider"', 'click "Ajouter"', 'click "Div bouton"', 'click "Onglet B"',
     'click "Fermer la fenêtre"', "click «L'été « chaud »»", "click 'Il dit \"oui\"'", 'click "Retirer"#2', "eval document.getElementById('log').textContent"],
     ['"un;visible;ajouter;divbtn;span;x;apos;quote;del-poire;"'], []),
    ("clic sur un bouton désactivé", "labels.html", ['click "Bloqué"'], ["désactivé"], ["✓"]),
    ("libellé absent", "labels.html", ['click "Nexistepas"'], ["aucun élément"], ["✓"]),
    ("formulaires", "forms.html", ['select "Pays" Allemagne', 'select "Langues" en', 'check "Grand"', 'check "Accepter les CGU"',
     'fill "Message" "  deux "', 'fill "Éditeur" riche', 'fill "Quantité" 7', 'fill "Date" 2026-12-25', 'fill "Volume" 80',
     "eval JSON.stringify([s.value,m.value,document.querySelector('[name=t]:checked').value,c.checked,document.querySelector('textarea').value,ed.textContent,document.querySelector('[type=date]').value,document.querySelector('[type=range]').value])"],
     ['valeur retenue : 10', '[\\"de\\",\\"en\\",\\"b\\",true,\\"  deux \\",\\"riche\\",\\"2026-12-25\\",\\"10\\"]'], []),
    ("champ désactivé", "forms.html", ['fill "Désactivé" y'], ["désactivé"], ["✓"]),
    ("champ en lecture seule", "forms.html", ['fill "Lecture seule" y'], ["lecture seule"], ["✓"]),
    ("champ activé après un délai", "forms.html", ['click "Activer"', 'fill "Tardif" ok', "eval tard.value"], ['→ "ok"'], []),
    ("shadow DOM ouvert et fermé, iframe", "shadow.html", ['click "Bouton ouvert"', 'click "Bouton fermé"', 'click "Bouton du cadre"', 'fill "Champ du cadre" b'],
     ['"Ouvert cliqué"', '"Fermé cliqué"', '"Cadre cliqué"', '"Champ du cadre" = "b"'], []),
    ("timer court avancé", "timers.html", ['click "Court"', "eval o.textContent"], ['"fait-300"'], []),
    ("eval après une requête", "timers.html", ['click "Réseau"', "eval o.textContent"], ['"réseau lent"'], []),
    ("horloge de la page cohérente", "undo.html", ['click "Horloge"', "eval o.textContent"], ['"écart 40', '/ 400 / true"'], []),
    ("chaîne de timers", "undo.html", ['click "Chaîne"', "eval o.textContent.match(/chaîne (\\d+) (\\d+)/).slice(1).every((x, i) => Math.abs(x - [200, 300][i]) <= 2)"], ['→ "true"'], []),
    ("rendu différé après réseau", "undo.html", ['click "Debounce réseau"', "eval o.textContent"], ['"rendu lent"'], []),
    ("annuler dans le même lot", "undo.html", ['click "Supprimer"', 'click "Annuler"', "eval o.textContent"], ['"restauré"'], []),
    ("boucle de scrutation non déroulée", "undo.html", ['click "Scruter"', "eval o.textContent"], ['"poll 4"'], []),
    ("maxlength respecté", "undo.html", ['fill "Code" 12345'], ["valeur retenue : 123"], []),
    ("touches nommées", "keys.html", ['press "Saisie" a', "press F5", "press Shift+A", "press Insert", "press CapsLock", "eval i.value"], ['→ "aA"'], []),
    ("confirm / prompt", "dialogs.html", ['click "Confirmer"', 'click "Demander"', "eval o.textContent"], ["! confirm: Sûr ?", "! prompt: Nom ?", '"def"'], []),
    ("window.open dans l'onglet", "dialogs.html", ['click "Popup"', "eval location.pathname"], ['"/p2.html"'], []),
    ("diff + - ~ ↕", "diff.html", ['click "Retirer X"', 'click "Créer"', 'click "Renommer Y"', 'click "Tourner"'],
     ['+ [10] button "Nouveau"', '~ [5] button "Y2"', '- [2] button "X"', "↕ nouvel ordre"], []),
]


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target/release/domlite")
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", WEB), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    dl = __import__("subprocess").Popen([binary, "serve", "--port", str(API)], stderr=open(os.devnull, "w"))
    time.sleep(1)
    bad = 0
    try:
        call("goto", {"url": "about:blank"})
        for name, page, actions, want, never in CASES:
            call("goto", {"url": B + page})
            t = time.perf_counter()
            out = act(*actions)
            ms = (time.perf_counter() - t) * 1000
            ok = all(w in out for w in want) and not any(out.startswith(n) for n in never)
            bad += not ok
            print(f"{'✓' if ok else '✗'} {name:42} {ms:6.0f} ms")
            if not ok:
                print("   " + out[:900].replace("\n", "\n   "))
        # Navigation : erreurs et pages sans élément.
        for name, url, want, limit in [("404 signalé, contenu montré", B + "404", ["HTTP 404", "Not found"], 5),
                                       ("JSON montré", B + "json", ['{"a":1}'], 5),
                                       ("boucle de redirections", B + "loop", ["ERR_TOO_MANY_REDIRECTS"], 5),
                                       ("serveur muet : arrêt à 15 s", B + "hang", ["pas de réponse du serveur"], 20)]:
            t = time.perf_counter()
            out = call("goto", {"url": url}, timeout=60)
            s = time.perf_counter() - t
            ok = all(w in out for w in want) and s < limit
            bad += not ok
            print(f"{'✓' if ok else '✗'} {name:42} {s * 1000:6.0f} ms")
            if not ok:
                print("   " + out[:500].replace("\n", "\n   "))
    finally:
        dl.terminate()
        srv.shutdown()
    n = len(CASES) + 4
    print(f"\n{n - bad}/{n} cas corrects")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
