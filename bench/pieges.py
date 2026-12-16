#!/usr/bin/env python3
"""Pages pièges (demo/pieges/) : chaque cas vérifie le résultat réel dans la page, pas seulement le « ✓ ».

Usage : python3 bench/pieges.py [binaire]     (par défaut target/release/domlite)
Couvre : navigation pendant un lot (synchrone, timer, formulaire), libellés ambigus, éléments désactivés ou
en lecture seule, formulaires, shadow DOM fermé, iframe, timers (avance, horloge de la page, annulation,
chaînes, rendu après réseau), touches nommées, dialogues, diff, erreurs de navigation.
"""
import os, http.server, json, os, sys, threading, time, urllib.parse, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PAGES = os.path.join(ROOT, "demo", "pieges")
WEB, API = int(os.environ.get("PIEGES_WEB", 8791)), int(os.environ.get("PIEGES_API", 7951))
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
        if u.path == "/defi":  # défi anti-robot bloqué (Cloudflare) : 403, page vide, ne redirige jamais
            return self.reply(403, "text/html", b"<title>Just a moment...</title><body></body>")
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


# (nom, page, actions, textes attendus dans la réponse, textes interdits[, durée maximale en ms])
CASES = [
    ("lien puis libellés sur la page 2", "nav.html", ['click "Aller page 2"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("location.href synchrone", "nav.html", ['click "Saut sync"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("navigation par un timer (0 ms)", "nav.html", ['click "Saut async"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("navigation par un timer (700 ms)", "nav.html", ['click "Saut lent"', 'fill "Nom" Léo', 'click "Saluer"', "text 100"], ["✓ 4/4", "Bonjour Léo"], []),
    ("navigation puis id de l'ancienne page", "nav.html", ['click "Saut async"', "click 2"], ["⚠ 1/2", "1 action(s) non exécutée(s)"], ["✓"]),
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
    ("horloge de la page cohérente", "undo.html", ['click "Horloge"', "eval (([, a, b, c]) => a >= 400 && a <= 410 && b >= 400 && b <= 410 && c == 'true')(o.textContent.match(/écart (\\d+) \\/ (\\d+) \\/ (\\w+)/))"], ['→ "true"'], []),
    ("chaîne de timers", "undo.html", ['click "Chaîne"', "eval o.textContent.match(/chaîne (\\d+) (\\d+)/).slice(1).every((x, i) => Math.abs(x - [200, 300][i]) <= 2)"], ['→ "true"'], []),
    ("rendu différé après réseau", "undo.html", ['click "Debounce réseau"', "eval o.textContent"], ['"rendu lent"'], []),
    ("annuler dans le même lot", "undo.html", ['click "Supprimer"', 'click "Annuler"', "eval o.textContent"], ['"restauré"'], []),
    ("boucle de scrutation non déroulée", "undo.html", ['click "Scruter"', "eval o.textContent"], ['"poll 4"'], []),
    ("maxlength respecté", "undo.html", ['fill "Code" 12345'], ["valeur retenue : 123"], []),
    ("touches nommées", "keys.html", ['press "Saisie" a', "press F5", "press Shift+A", "press Insert", "press CapsLock", "eval i.value"], ['→ "aA"'], []),
    ("confirm / prompt", "dialogs.html", ['click "Confirmer"', 'click "Demander"', "eval o.textContent"], ["! confirm: Sûr ?", "! prompt: Nom ?", '"def"'], []),
    ("window.open dans l'onglet", "dialogs.html", ['click "Popup"', "eval location.pathname"], ['"/p2.html"'], []),
    ("animation lancée par l'action : pas 3 s", "anim.html", ['click "Animer"', "eval o.textContent"], ['→ "anim '], [], 1500),
    ("progression courte puis résultat attendu", "anim.html", ['click "Calculer"', "text 200"], ["Résultat prêt", "progression 100 %"], [], 1500),
    ("carrousel et horloge déjà vivants", "anim.html", ['click "Simple"', "eval o.textContent"], ['→ "simple"'], [], 300),
    ("setInterval sans fin lancé par l'action", "anim.html", ['click "Tourner sans fin"', "eval o.textContent"], ['→ "tour '], [], 1500),
    ("shadow DOM déclaratif (rendu serveur)", "dsd.html", ['click "Changer le thème"', 'click "Se connecter"'], ["✓ 2/2", '"Thème sombre"'], []),
    # Sans action : on vérifie l'index renvoyé par goto ; « interdits » : textes absents de toute la réponse.
    ("liens de même adresse, textes distincts", "dsd.html", [], ["45 comments", "12 comments", "3 hours ago", "1 hour ago"], []),
    ("image + titre de même adresse fusionnés", "dsd.html", [], ["• [7] Affiche de Dune — film"], ["[8]", "— —"]),
    ("libellé projeté par un slot (shadow fermé)", "dsd.html", ['click "Exécuter"', "eval document.getElementById('r2').textContent"], ['→ "lancé"'], []),
    ("aria-labelledby dans un shadow root", "dsd.html", [], ['"Documentation"'], []),
    ("« payer ou accepter » : refus non cliqué", "payer.html", ["eval location.hash"], ['→ ""'], []),
    ("page vide qui redirige en JS", "vide.html", [], ["Page 2", "Saluer"], []),
    ("goto annulé par la redirection de la page d'avant", "fuite.html", ["goto " + B + "slow?ms=500", "eval location.pathname"], ['"/slow"'], []),
    ("contenteditable : espaces gardées comme à la frappe", "forms.html", ['fill "Éditeur" " a  b "', "eval JSON.stringify(ed.innerText.replace(/\u00a0/g, ' '))"], ['" a  b "'], []),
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
        # PIEGES_SEUL="texte" : seulement les cas dont le nom contient ce texte (répété PIEGES_N fois).
        seul, rep = os.environ.get("PIEGES_SEUL", ""), int(os.environ.get("PIEGES_N", "1"))
        cases = [c for c in CASES if seul in c[0]] * rep
        for name, page, actions, want, never, *lim in cases:
            g = call("goto", {"url": B + page})
            t = time.perf_counter()
            out = act(*actions) if actions else g
            ms = (time.perf_counter() - t) * 1000
            bad_txt = any((n in out) if not actions else out.startswith(n) for n in never)
            ok = all(w in out for w in want) and not bad_txt and (not lim or ms < lim[0])
            bad += not ok
            print(f"{'✓' if ok else '✗'} {name:42} {ms:6.0f} ms")
            if not ok:
                print("   " + out[:900].replace("\n", "\n   "))
        # Navigation : erreurs et pages sans élément.
        for name, url, want, limit in [] if seul else [("404 signalé, contenu montré", B + "404", ["HTTP 404", "Not found"], 5),
                                       ("JSON montré", B + "json", ['{"a":1}'], 5),
                                       ("boucle de redirections", B + "loop", ["ERR_TOO_MANY_REDIRECTS"], 5),
                                       ("serveur muet : arrêt à 15 s", B + "hang", ["pas de réponse du serveur"], 20),
                                       ("défi 403 vide : réponse sans attendre", B + "defi", ["HTTP 403"], 1.5),
                                       ("about:blank sans attente", "about:blank", ["0 éléments"], 1)]:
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
    n = len(cases) + (0 if seul else 6)
    print(f"\n{n - bad}/{n} cas corrects")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
