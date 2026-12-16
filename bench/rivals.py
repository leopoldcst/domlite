#!/usr/bin/env python3
"""domlite face à agent-browser (Vercel) et Playwright MCP (Microsoft), sur les mêmes tâches.

Chaque outil est utilisé de deux façons :
  - « typique » : ce que fait un agent en suivant la doc de l'outil (lire la page, puis agir avec les refs) ;
  - « 1 appel » : le meilleur cas, toute la tâche dans un seul appel (batch / code Playwright / act).
Pour chaque essai : nombre d'appels (= allers-retours du modèle), temps d'exécution des outils,
caractères renvoyés au modèle, et vérification du résultat.

Usage : python3 bench/rivals.py <dossier_node_modules_concurrents> [--runs N] [--only S1,S2]
Même Chromium pour tous (chrome-headless-shell de Playwright).
"""
import argparse, glob, json, os, re, statistics, subprocess, sys, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CHROME = glob.glob(os.path.expanduser("~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell"))[0]
DEMO = "http://localhost:8766"
WIKI_HOME = "https://fr.wikipedia.org/wiki/Wikip%C3%A9dia:Accueil_principal"
ARTICLES = [f"https://fr.wikipedia.org/wiki/{a}" for a in
            ["Rust_(langage)", "Go_(langage)", "Zig_(langage)", "C%2B%2B", "Python_(langage)"]]


PWCWD = os.path.join(__import__("tempfile").gettempdir(), "domlite-rivals-pwcwd")
os.makedirs(PWCWD, exist_ok=True)


class Fail(Exception):
    pass


def ref(view, label, role=None):
    """Trouve la ref d'un élément dans un snapshot, comme le ferait le modèle en le lisant."""
    for line in view.splitlines():
        if label in line and (role is None or role in line):
            m = (re.search(r"ref=(\w*e\d+)", line) or re.search(r"\[(\d+)\] \"?" + re.escape(label), line)
                 or re.search(r"^\s*[+~]?\s*\[(\d+)\]", line))
            if m:
                return m.group(1)
    raise Fail(f"ref introuvable : {label}")


# ───────────────────────────── outils ─────────────────────────────

class Domlite:
    name = "domlite"

    def __init__(self, nm):
        self.bin = os.path.join(ROOT, "target/release/domlite")
        self.p = subprocess.Popen([self.bin, "serve", "--port", "7920"], stderr=subprocess.DEVNULL)
        time.sleep(0.5)
        self.call("goto", {"url": "about:blank"})

    def call(self, tool, args):
        req = urllib.request.Request(f"http://127.0.0.1:7920/{tool}?format=text", data=json.dumps(args).encode())
        t = time.perf_counter()
        with urllib.request.urlopen(req, timeout=120) as r:
            body = r.read().decode()
        return body, time.perf_counter() - t

    def act(self, *actions):
        return self.call("act", {"actions": list(actions)})

    def look(self, n):
        return self.call("observe", {}) if n == 0 else self.call("text", {"max": 1500})

    def close(self):
        self.p.terminate()


class AgentBrowser:
    name = "agent-browser"

    def __init__(self, nm):
        self.bin = os.path.join(nm, "agent-browser/bin/agent-browser-linux-x64")
        self.env = dict(os.environ, AGENT_BROWSER_EXECUTABLE_PATH=CHROME, AGENT_BROWSER_SESSION="rivals")
        self.run("open", "about:blank")

    def run(self, *args, stdin=None):
        t = time.perf_counter()
        r = subprocess.run([self.bin, *args], capture_output=True, text=True, env=self.env, input=stdin, timeout=120)
        return r.stdout + r.stderr, time.perf_counter() - t

    def batch(self, *cmds):
        return self.run("batch", "--bail", *cmds)

    def look(self, n):
        return self.batch("wait 1000", "snapshot -c") if n == 0 else self.run("get", "text", "body")

    def close(self):
        subprocess.run([self.bin, "close"], env=self.env, capture_output=True)


class PlaywrightMCP:
    name = "playwright-mcp"

    def __init__(self, nm):
        self.p = subprocess.Popen(["node", os.path.join(nm, "@playwright/mcp/cli.js"), "--headless", "--isolated",
                                   "--executable-path", CHROME], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True, bufsize=1, cwd=PWCWD)
        self.n = 0
        self.rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "b", "version": "1"}})
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        self.call("browser_navigate", {"url": "about:blank"})

    def rpc(self, method, params):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n")
        while True:
            m = json.loads(self.p.stdout.readline())
            if m.get("id") == self.n:
                return m

    def call(self, tool, args):
        t = time.perf_counter()
        m = self.rpc("tools/call", {"name": tool, "arguments": args})
        d = time.perf_counter() - t
        res = m.get("result") or {}
        text = "\n".join(c.get("text", "") for c in res.get("content", []))
        if "error" in m:
            text += json.dumps(m["error"])
        return text, d

    def look(self, n):
        return self.call("browser_wait_for", {"time": 1}) if n == 0 else self.call("browser_snapshot", {})

    def find(self, steps, label, role=None):
        """Ref dans la dernière réponse ; sinon l'agent demande un snapshot (un appel de plus)."""
        try:
            return ref(steps[-1][0], label, role)
        except Fail:
            steps.append(self.call("browser_snapshot", {}))
            return ref(steps[-1][0], label, role)

    def code(self, js):
        return self.call("browser_run_code_unsafe", {"code": js})

    def close(self):
        self.p.terminate()


# ───────────────────────────── scénarios ─────────────────────────────
# Chaque fonction renvoie la liste des (réponse, durée) des appels faits.

def s1(tool, mode):
    """Boutique : chercher « chaussures », catégorie Livres, « En stock », appliquer, lire les résultats."""
    u = f"{DEMO}/index.html"
    if tool.name == "domlite":
        if mode == "1 appel":
            return [tool.act(f"goto {u}", 'fill "Rechercher" chaussures', 'select "Catégorie" Livres',
                             'check "En stock"', 'click "Appliquer les filtres"')]
        a = tool.call("goto", {"url": u})
        b = tool.act(f"fill {ref(a[0], 'Rechercher un produit')} chaussures", f"select {ref(a[0], 'Catégorie')} Livres",
                     f"check {ref(a[0], 'En stock')}", f"click {ref(a[0], 'Appliquer les filtres')}")
        return [a, b]
    if tool.name == "agent-browser":
        if mode == "1 appel":
            return [tool.batch(f"open {u}", "find placeholder 'Rechercher un produit' fill chaussures",
                               "select 'select' Livres", "find label 'En stock uniquement' check",
                               "find role button click --name 'Appliquer les filtres'", "wait --text 'chaussures n°1'", "snapshot -c")]
        a = tool.batch(f"open {u}", "snapshot -i")
        b = tool.batch(f"fill @{ref(a[0], 'Rechercher un produit')} chaussures", f"select @{ref(a[0], 'combobox')} Livres",
                       f"check @{ref(a[0], 'checkbox')}", f"click @{ref(a[0], 'Appliquer les filtres')}", "wait --text 'chaussures n°1'", "snapshot -c")
        return [a, b]
    if mode == "1 appel":
        return [tool.code(f"""async (page) => {{ await page.goto('{u}');
  await page.getByPlaceholder('Rechercher un produit').fill('chaussures');
  await page.getByLabel('Catégorie').selectOption('Livres');
  await page.getByLabel('En stock uniquement').check({{force: true}});
  await page.getByRole('button', {{name: 'Appliquer les filtres'}}).click();
  await page.getByText('chaussures n°1').waitFor();
  return await page.locator('main').innerText(); }}""")]
    st = [tool.call("browser_navigate", {"url": u}), tool.call("browser_snapshot", {})]
    v = st[-1][0]
    st.append(tool.call("browser_fill_form", {"fields": [
        {"name": "Recherche", "type": "textbox", "target": ref(v, "Rechercher un produit"), "value": "chaussures"},
        {"name": "Catégorie", "type": "combobox", "target": ref(v, "combobox"), "value": "Livres"},
        {"name": "En stock", "type": "checkbox", "target": ref(v, "checkbox"), "value": "true"}]}))
    st.append(tool.call("browser_click", {"element": "Appliquer", "target": ref(v, "Appliquer les filtres")}))
    return st


def s2(tool, mode):
    """Wikipédia : depuis l'accueil, chercher « Rust (langage) » et lire le début de l'article."""
    if tool.name == "domlite":
        if mode == "1 appel":
            return [tool.act(f"goto {WIKI_HOME}", 'fill "Rechercher sur Wikipédia" Rust (langage)', "press Enter", "text 1500")]
        a = tool.call("goto", {"url": WIKI_HOME})
        i = ref(a[0], "Rechercher sur Wikipédia")
        return [a, tool.act(f"fill {i} Rust (langage)", f"press {i} Enter", "text 1500")]
    if tool.name == "agent-browser":
        if mode == "1 appel":
            return [tool.batch(f"open {WIKI_HOME}", "find placeholder 'Rechercher sur Wikipédia' fill 'Rust (langage)'",
                               "press Enter", "wait --load load", "get text main")]
        a = tool.batch(f"open {WIKI_HOME}", "snapshot -i")
        i = ref(a[0], "Rechercher sur Wikipédia", "searchbox")
        return [a, tool.batch(f"fill @{i} 'Rust (langage)'", "press Enter", "wait --load load", "get text main")]
    if mode == "1 appel":
        return [tool.code(f"""async (page) => {{ await page.goto('{WIKI_HOME}');
  await page.getByPlaceholder('Rechercher sur Wikipédia').first().fill('Rust (langage)');
  await page.keyboard.press('Enter'); await page.waitForURL(/Rust/);
  return (await page.locator('#mw-content-text').innerText()).slice(0, 1500); }}""")]
    st = [tool.call("browser_navigate", {"url": WIKI_HOME})]
    i = tool.find(st, "Rechercher sur Wikipédia", "searchbox")
    st.append(tool.call("browser_type", {"element": "Recherche", "target": i, "text": "Rust (langage)", "submit": True}))
    return st


def s3(tool, mode):
    """Lire le début de 5 articles Wikipédia."""
    if tool.name == "domlite":
        if mode == "1 appel":
            return [tool.call("read", {"urls": ARTICLES, "max": 1500})]
        out = []
        for u in ARTICLES:
            out.append(tool.act(f"goto {u}", "text 1500"))
        return out
    if tool.name == "agent-browser":
        if mode == "1 appel":
            return [tool.batch(*[f"read {u}" for u in ARTICLES])]
        return [tool.batch(f"open {u}", "get text main") for u in ARTICLES]
    if mode == "1 appel":
        return [tool.code("""async (page) => { const urls = %s; const ctx = page.context();
  const out = await Promise.all(urls.map(async (u) => { const p = await ctx.newPage(); await p.goto(u);
    const t = (await p.locator('#mw-content-text').innerText()).slice(0, 1500); await p.close(); return u + '\\n' + t; }));
  return out.join('\\n\\n'); }""" % json.dumps(ARTICLES))]
    st = []
    for u in ARTICLES:
        st += [tool.call("browser_navigate", {"url": u}), tool.call("browser_snapshot", {})]
    return st


def s4(tool, mode):
    """Parcours : ouvrir le menu → page Nouveautés → obtenir le code promo (alerte JS)."""
    u = f"{DEMO}/index.html"
    if tool.name == "playwright-mcp":
        while True:  # repartir d'un seul onglet (hors mesure)
            r = tool.call("browser_tabs", {"action": "list"})[0]
            if "- 1:" not in r:
                break
            tool.call("browser_tabs", {"action": "close", "index": 1})
    if tool.name == "domlite":
        if mode == "1 appel":
            return [tool.act(f"goto {u}", 'click "Menu"', 'click "Nouveautés"', 'click "Obtenir le code"')]
        a = tool.call("goto", {"url": u})
        b = tool.act(f"click {ref(a[0], 'Menu')}")
        c = tool.act(f"click {ref(b[0], 'Nouveautés')}")
        return [a, b, c, tool.act(f"click {ref(c[0], 'Obtenir le code')}")]
    if tool.name == "agent-browser":
        if mode == "1 appel":
            return [tool.batch(f"open {u}", "find role button click --name Menu", "find text Nouveautés click",
                               "find role button click --name 'Obtenir le code'", "snapshot -i")]
        a = tool.batch(f"open {u}", "snapshot -i")
        b = tool.batch(f"click @{ref(a[0], 'Menu')}", "snapshot -i")
        c = tool.batch(f"click @{ref(b[0], 'Nouveautés')}", "snapshot -i")
        return [a, b, c, tool.batch(f"click @{ref(c[0], 'Obtenir le code')}", "snapshot -i")]
    if mode == "1 appel":
        return [tool.code(f"""async (page) => {{ let msg = '';
  page.once('dialog', d => {{ msg = d.message(); d.accept(); }});
  await page.goto('{u}'); await page.getByRole('button', {{name: 'Menu'}}).click();
  const [p2] = await Promise.all([page.context().waitForEvent('page'), page.getByText('Nouveautés').click()]);
  p2.once('dialog', d => {{ msg = d.message(); d.accept(); }});
  await p2.getByRole('button', {{name: 'Obtenir le code'}}).click(); await p2.waitForTimeout(50);
  return msg; }}""")]
    st = [tool.call("browser_navigate", {"url": u})]
    st.append(tool.call("browser_click", {"element": "Menu", "target": tool.find(st, 'button "Menu"')}))
    st.append(tool.call("browser_click", {"element": "Nouveautés", "target": tool.find(st, "Nouveautés")}))
    st.append(tool.call("browser_tabs", {"action": "select", "index": 1}))  # le lien a ouvert un nouvel onglet
    st.append(tool.call("browser_click", {"element": "Code", "target": tool.find(st, "Obtenir le code")}))
    return st


def s5(tool, mode):
    """Page dynamique : charger les produits (fetch) et lire la liste."""
    u = f"{DEMO}/api.html"
    if tool.name == "domlite":
        if mode == "1 appel":
            return [tool.act(f"goto {u}", 'click "Charger les produits"', "text 1500")]
        a = tool.call("goto", {"url": u})
        return [a, tool.act(f"click {ref(a[0], 'Charger les produits')}", "text 1500")]
    if tool.name == "agent-browser":
        if mode == "1 appel":
            return [tool.batch(f"open {u}", "find role button click --name 'Charger les produits'",
                               "wait --text 'Produit 10'", "get text body")]
        a = tool.batch(f"open {u}", "snapshot -i")
        return [a, tool.batch(f"click @{ref(a[0], 'Charger les produits')}", "wait --text 'Produit 10'", "get text body")]
    if mode == "1 appel":
        return [tool.code(f"""async (page) => {{ await page.goto('{u}');
  await page.getByRole('button', {{name: 'Charger les produits'}}).click();
  await page.getByText('Produit 10', {{exact: false}}).first().waitFor(); return await page.locator('body').innerText(); }}""")]
    st = [tool.call("browser_navigate", {"url": u})]
    st.append(tool.call("browser_click", {"element": "Charger", "target": tool.find(st, "Charger les produits")}))
    return st


BOOKS = "https://books.toscrape.com/"


def s6(tool, mode):
    """Tâche longue : catégorie Mystery de books.toscrape, tous les livres de toutes les pages."""
    if tool.name == "domlite":
        if mode == "1 appel":
            return [tool.act(f"goto {BOOKS}", 'click "Mystery"', 'pages "next" 10')]
        a = tool.call("goto", {"url": BOOKS})
        b = tool.act(f"click {ref(a[0], 'Mystery')}")
        return [a, b, tool.act(f"click {ref(b[0], 'next')}")]
    if tool.name == "agent-browser":
        if mode == "1 appel":
            return [tool.batch(f"open {BOOKS}", "find text Mystery click", "wait --load load", "snapshot -i -c",
                               "find text next click", "wait --load load", "snapshot -i -c")]
        a = tool.batch(f"open {BOOKS}", "snapshot -i")
        b = tool.batch(f"click @{ref(a[0], 'Mystery')}", "wait --load load", "snapshot -i")
        return [a, b, tool.batch(f"click @{ref(b[0], 'next')}", "wait --load load", "snapshot -i")]
    if mode == "1 appel":
        return [tool.code(f"""async (page) => {{ await page.goto('{BOOKS}');
  await page.getByRole('link', {{name: 'Mystery'}}).click(); const out = [];
  for (;;) {{ for (const a of await page.locator('article.product_pod').all())
      out.push((await a.locator('h3 a').getAttribute('title')) + ' ' + (await a.locator('.price_color').innerText()));
    const nx = page.getByRole('link', {{name: 'next'}}); if (!(await nx.count())) break; await nx.click(); }}
  return out.join('\\n'); }}""")]
    st = [tool.call("browser_navigate", {"url": BOOKS})]
    st.append(tool.call("browser_click", {"element": "Mystery", "target": tool.find(st, '"Mystery"')}))
    st.append(tool.call("browser_click", {"element": "next", "target": tool.find(st, '"next"')}))
    if "1st to Die" not in st[-1][0]:
        st.append(tool.call("browser_snapshot", {}))
    return st


SCEN = {
    "S1": ("Boutique : recherche + 3 filtres + résultats", s1, ["chaussures n°1"]),
    "S2": ("Wikipédia : recherche + lecture", s2, ["langage de programmation"]),
    "S3": ("Lire 5 articles Wikipédia", s3, ["Rust", "Go", "Zig", "C++", "Python"]),
    "S4": ("Parcours 2 pages + alerte JS", s4, ["PROMO20"]),
    "S5": ("Page dynamique (fetch) + lecture", s5, ["Produit 10"]),
    "S6": ("Tâche longue : catégorie, 2 pages, tous les livres", s6, ["Sharp Objects", "1st to Die"]),
}


def measure(tool, key, mode, runs):
    _, fn, checks = SCEN[key]
    times, res = [], None
    for k in range(runs + 1):  # 1er essai = chauffe, non compté
        try:
            steps = fn(tool, mode)
        except Fail as e:
            return dict(ok=False, err=str(e))
        except Exception as e:
            return dict(ok=False, err=f"{type(e).__name__}: {e}"[:200])
        retries = 0
        while retries < 2 and [c for c in checks if c not in "\n".join(b for b, _ in steps)]:
            steps.append(tool.look(retries))  # l'agent ne voit pas le résultat : il attend et relit
            retries += 1
        full = "\n".join(b for b, _ in steps)
        missing = [c for c in checks if c not in full]
        if missing:
            return dict(ok=False, err=f"résultat absent : {missing}", sample=full[-400:])
        if k:
            times.append(sum(d for _, d in steps))
        res = dict(ok=True, calls=len(steps), chars=len(full), retries=retries)
    res["ms"] = statistics.median(times) * 1000
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("node_modules")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--only", default="")
    ap.add_argument("--tools", default="domlite,agent-browser,playwright-mcp")
    ap.add_argument("--json", default="")
    a = ap.parse_args()
    keys = [k for k in SCEN if not a.only or k in a.only.split(",")]
    http = subprocess.Popen([sys.executable, "-m", "http.server", "8766", "--bind", "127.0.0.1", "--directory",
                             os.path.join(ROOT, "demo")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    results = {}
    try:
        for cls in (Domlite, AgentBrowser, PlaywrightMCP):
            if cls.name not in a.tools.split(","):
                continue
            t = time.perf_counter()
            tool = cls(a.node_modules)
            cold = time.perf_counter() - t
            results[cls.name] = {"_démarrage": cold}
            try:
                for k in keys:
                    for mode in ("typique", "1 appel"):
                        r = measure(tool, k, mode, a.runs)
                        results[cls.name][f"{k}|{mode}"] = r
                        print(f"{cls.name:15} {k} {mode:8} " + (
                            f"{r['calls']:2} appels {r['ms']:7.0f} ms {r['chars']:7} car." + (f"  ({r['retries']} rattrapage)" if r['retries'] else "") if r["ok"] else f"✗ {r['err']}"),
                            flush=True)
            finally:
                tool.close()
    finally:
        http.terminate()
    if a.json:
        json.dump(results, open(a.json, "w"), ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
