<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/domlite-mark-white.svg">
    <img src="assets/logo/domlite-mark.svg" alt="Logo domlite" width="140">
  </picture>
</p>

<h1 align="center">domlite</h1>

<p align="center">
  <b>Le navigateur des agents IA : une tâche entière en un seul appel.</b><br>
  Moteur Rust · Chromium piloté en CDP · MCP, API HTTP et shell
</p>

domlite pilote Chromium pour un agent IA (Claude Code ou tout client MCP). Au lieu du DOM complet ou d'une
capture d'écran, l'agent reçoit un **index compact des éléments interactifs, groupés par zone**, puis
**seulement ce qui a changé**. Il vise les éléments **par leur libellé**, enchaîne actions et pages dans le
**même appel**, et domlite attend **exactement** la fin de la réaction de la page, sans aucun délai fixe :

```
> goto localhost:8766 ; fill "Rechercher" chaussures ; select "Catégorie" Livres ; check "En stock" ; click "Appliquer les filtres"
✓ 5/5 actions · navigation · 33 ms
  fill "Rechercher" "chaussures" → [3]
  ...
## form
[3] input "Rechercher un produit" = "chaussures"
[5] select "Catégorie" = "Livres" {Toutes|Livres|Jeux}
[7] checkbox [x] "En stock uniquement"
## main
[11] button "Ajouter au panier" ‹chaussures n°1 — 10 €›
[12] button "Ajouter au panier" ‹chaussures n°2 — 20 €›
```

Format : `[id] rôle "libellé"` puis l'état : `= "valeur"`, `[x]`, `{options}`, `(ouvert)`, `(actuel)`,
`*requis`, `(désactivé)`, `⚠ "message d'erreur"`, `↗domaine-externe`, `‹contexte›` (libellés en double).
En tête : titre, URL, nombre d'éléments, défilement, `HTTP 404`, élément actif, **modale ouverte**.
Messages `role=alert/status` et `alert()` : lignes `! …`. Les liens consécutifs sont listés en ligne
(`liens : [9] Début · [10] Histoire`) ; sur une grosse page l'index est limité (~2 500 caractères) en
gardant les contrôles et ce qui est à l'écran, le reste se retrouve avec `index filter="mot"`.

## Ce que domlite fait mieux que les autres outils

Comparé à [agent-browser](https://github.com/vercel-labs/agent-browser) (Vercel, 0.45.1) et
[Playwright MCP](https://github.com/microsoft/playwright-mcp) (Microsoft, 0.0.87) : même machine, même
Chromium, médiane de 5 essais, **résultat vérifié à chaque essai** (`python3 bench/rivals.py`, détail dans
[BENCHMARK.md](BENCHMARK.md)).

- **Une tâche = un appel.** Ciblage par libellé et attente automatique de chaque élément : un seul `act`
  remplit, coche, clique, change de page et lit le résultat. En usage typique, Playwright MCP demande 4 à 10
  appels là où domlite en demande 1 ou 2. Or chaque appel est un aller-retour du modèle, plusieurs secondes :
  c'est le coût qui domine.
- **Des attentes exactes au lieu de délais fixes.** Navigation détectée par CDP, calme du DOM, requêtes
  fetch/XHR, timers créés par l'action (les courts partent tout de suite), spinners et `aria-busy`. Sur les
  pages locales ou dynamiques, domlite est **19 à 27× plus rapide** que le meilleur concurrent.
- **Beaucoup moins de texte à lire.** Sur 14 vrais sites, 2 200 à 3 800 caractères par page contre 7 000 à
  66 000 pour agent-browser. Lire 5 articles : 8 k caractères contre 258 k (agent-browser) et jusqu'à
  1,1 million en usage typique (Playwright MCP).
- **Rien ne se perd.** Les `alert/confirm/prompt` remontent à l'agent (agent-browser les ferme seul : le
  message n'arrive jamais), shadow DOM **même fermé**, iframes de même origine, cases à cocher stylées, listes
  rendues en une ligne par item avec leur contexte (`‹chaussures n°1 — 10 €›`).
- **Bandeaux cookies refusés automatiquement**, toujours avec le choix le plus protecteur. Sur Le Monde ou la
  BBC, agent-browser ne voit que la fenêtre de consentement ; domlite voit la page.
- **Du parallèle et du répété, sans repasser par le modèle.** `read` lit plusieurs pages en même temps, `act`
  accepte 2 à 8 tâches parallèles ou une liste de valeurs, et les recettes (`flow_save` / `domlite run`)
  rejouent une démarche sans IA du tout.
- **Un seul binaire Rust**, sans Node, avec Chromium préchauffé.

| Scénario (meilleur mode de chaque outil) | domlite | agent-browser | Playwright MCP |
|---|---|---|---|
| Boutique : recherche + 3 filtres | **33 ms** · 1 appel | 1 585 ms | 898 ms · 4 appels |
| Parcours 2 pages + alerte JS | **50 ms** | ✗ message de l'alerte perdu | 937 ms |
| Page dynamique (fetch) | **31 ms** | 648 ms | 606 ms |
| Lire 5 articles | **458 ms** · 8 k car. | 1 657 ms · 258 k car. | 1 206 ms · 8,6 k car. |
| 2 pages, tous les livres | **188 ms** | 266 ms | 857 ms |
| Wikipédia : recherche + lecture | 1 029 ms · 4,7 k car. | **841 ms** · 45 k car. | 1 177 ms · 2 k car. |

Honnêtement : quand le réseau du site domine (Wikipédia, pagination distante), les trois outils se valent à
±30 % d'un passage à l'autre, et agent-browser gagne parfois. Sur la boutique, une partie de l'écart vient du
`wait --load networkidle` d'agent-browser ; avec une attente plus fine il descend à 590–850 ms, et domlite reste
15 à 20× plus rapide.

## Démarrer

```bash
git clone https://github.com/leopoldcst/domlite && cd domlite
```

```bash
cargo build --release
```

```bash
claude mcp add domlite -- "$PWD/target/release/domlite" mcp
```

Chromium est cherché dans `--chrome`, `$DOMLITE_CHROME`, `~/.cache/ms-playwright`, puis le `PATH`
(`npx playwright install chromium` en installe un).

## Architecture

```
AGENT IA ── MCP (stdio) · API HTTP (127.0.0.1) · shell
MOTEUR RUST
 ├── index sémantique du DOM      agent.js : rôles, libellés, valeurs, shadow DOM (même fermé), iframes
 ├── détection des modifications  MutationObserver → rescan seulement si le DOM a changé → diff + / - / ~
 ├── exécution groupée            actions consécutives envoyées en un seul Runtime.evaluate
 ├── cache des éléments           WeakMap côté page, BTreeMap côté Rust (index/filtre sans toucher la page)
 ├── attentes événementielles     navigation (événements CDP), DOM calme, fetch/XHR en cours, timers de l'action
 └── filtrage des ressources      images, vidéos, polices, régies pub/traqueurs bloquées dans Chromium
CHROMIUM (chrome-headless-shell de préférence)
```

Les clics sont **directs** (`pointerdown/mousedown/mouseup` synthétiques puis `el.click()`) : ni
défilement, ni déplacement de souris, et ça marche même hors écran. `mouse N` fait un vrai clic souris si
un site l'exige. `window.open` et `target=_blank` restent dans l'onglet ; `alert/confirm/prompt` ne
bloquent jamais (le message est remonté avec `!`).

## Utiliser

Avec Claude Code (serveur MCP) :

```bash
claude mcp add domlite -- /chemin/vers/domlite/target/release/domlite mcp
```

Outils : `goto {url}` · `act {actions, settle?}` · `observe` · `index {filter?, limit?, refresh?}` ·
`text {id? | selector?, max?, from?}` · `read {urls[], max?}` (lecture **parallèle**, un onglet par page) ·
`net {filter?, last?, full?}` (réponses **JSON** reçues par la page : les données derrière l'affichage).

API HTTP :

```bash
./target/release/domlite serve --port 7777
```

```bash
curl -s localhost:7777/goto?format=text -d '{"url":"https://fr.wikipedia.org"}'
```

```bash
curl -s localhost:7777/act?format=text -d '{"actions":["fill 3 Rust", "press 3 Enter"]}'
```

Shell interactif (`goto URL`, `observe`, `index mots`, `text [id]`, sinon actions séparées par `;`) :

```bash
./target/release/domlite shell
```

Mesure sur un site :

```bash
./target/release/domlite bench https://www.lemonde.fr/
```

Options : `--headful` (voir la fenêtre), `--no-block` (tout charger), `--block-css` (plus rapide, visibilité
approximative), `--no-sandbox`.

## Actions

Une **cible** est un id (`3`) ou un libellé entre guillemets (`"Ajouter au panier"`, `"Ajouter au panier"#2`
pour la 2e correspondance). Le type d'action restreint la recherche (`fill` → champs, `select` → listes,
`check` → cases). Un libellé attend que l'élément apparaisse : un même `act` peut donc enchaîner plusieurs pages.

| Action | Effet |
|---|---|
| `goto URL` · `back` · `forward` | navigation |
| `click CIBLE` | clic direct |
| `fill CIBLE texte` | remplit instantanément (compatible React/Vue) |
| `type CIBLE texte` | frappe native (autocomplétions) |
| `select CIBLE Livres` | option par valeur ou libellé |
| `check CIBLE` / `uncheck CIBLE` | coche / décoche |
| `press Enter` / `press CIBLE Enter` / `press Ctrl+a` | touche réelle |
| `submit CIBLE` · `hover CIBLE` · `focus CIBLE` · `clear CIBLE` | |
| `scroll down/up/top/bottom` / `scroll CIBLE` | |
| `text [max]` | lit le contenu principal (sans menus ni boutons), cadres compris |
| `items [mot]` | seulement les items de liste (produits, résultats, lignes de tableau) |
| `pages "Suivant" N` / `pages scroll N` | suit la pagination (ou le défilement infini) jusqu'à N pages et renvoie **tous** les items, sans doublons |
| `wait texte attendu` / `wait 500` | rarement utile : les attentes sont automatiques |
| `eval expression` | JS arbitraire, renvoie la valeur |
| `mouse CIBLE` | vrai clic souris (secours) |

Une cible par libellé cherche aussi dans le placeholder, le `title`, le `name` et le texte de l'item ;
pour `click`, à défaut d'élément interactif, l'élément visible dont le texte est exactement celui demandé
(en-tête de colonne triable, onglet en `<span>`…).

Le lot s'arrête à la première erreur. Après une navigation, il continue si les actions suivantes visent
des libellés, et s'arrête si elles visent des ids de l'ancienne page.

Moins de tours pour le modèle :
- **Étape facultative** : suffixe `?` (`click? "Tout refuser"`) ; si la cible manque, l'étape est ignorée
  (`→ absent, ignoré`) au lieu d'arrêter le lot. Pour les bandeaux et fenêtres qui n'apparaissent pas toujours.
- **Libellé introuvable** : l'erreur donne les libellés proches avec leur id
  (`· proches : [55] link "Sharp Objects"`), ou les éléments du bon type s'il y en a peu : correction au tour
  suivant, sans relire l'index.
- **Bandeaux cookies refusés automatiquement** (choix le plus protecteur, jamais « accepter ») : règles
  des gestionnaires courants (Didomi, OneTrust, Cookiebot, Axeptio, Usercentrics, CookieYes, Complianz,
  tarteaucitron…), puis repli par texte (« Tout refuser », « Continuer sans accepter », « Reject all »…)
  dans un bandeau cookies, shadow DOM compris. Les murs « accepter ou s'abonner » ne sont pas touchés. La
  réponse le signale (`! cookies refusés automatiquement (OneTrust)`). `DOMLITE_KEEP_CONSENT=1` désactive.
- **Tâches parallèles** : `act {tasks: [[…], […]]}` exécute 2 à 8 listes d'actions indépendantes en même
  temps, la 1re dans l'onglet principal, les autres dans un onglet neuf chacune (elles commencent par `goto`,
  l'onglet est fermé à la fin). Mesure : les 5 tâches de `bench/tasks.py` (livres, TodoMVC, chargement,
  contrôles, Wikipédia) en 0,9–1,2 s et 1 appel, contre 5,6 s et 5 appels un par un.

## Tâches répétées et recettes

Même démarche pour plusieurs valeurs : des `{param}` dans les actions et une liste `args`, **un seul appel**,
chaque répétition vérifiée par `check` :

```json
{"actions": ["goto boutique.fr", "fill \"Rechercher\" {p}", "click \"OK\"", "items"],
 "args": [{"p": "chaussures"}, {"p": "pulls"}, {"p": "vestes"}], "check": "{p}"}
```

Pour réutiliser une démarche plus tard, sans le modèle :

| Outil / commande | Effet |
|---|---|
| `flow_save {name, params?, check?}` | enregistre le dernier `act` réussi ; `params` : `{"chaussures": "p"}` → `{p}` |
| `flow_run {name, args}` | rejoue pour un jeu ou une liste de jeux de valeurs |
| `flows` / `domlite flows` | liste les recettes |
| `domlite run NOM p=bottes -- p=chapeaux` | rejeu en ligne de commande (code de sortie 1 si un rejeu échoue) |

Recettes dans `$DOMLITE_FLOWS`, sinon `~/.local/share/domlite/flows/`.
10 recherches vérifiées : 45,5 s → 2,5 s de temps total estimé (×18), voir [BENCHMARK.md](BENCHMARK.md).

## Listes : une ligne par item

Les conteneurs répétés (carte produit, résultat, ligne de tableau, commentaire) sont détectés et rendus
sur une ligne : éléments cliquables puis texte de l'item. Les liens en double (image + titre) sont fusionnés.

```
• [55] It's Only the Himalayas · [57] button "Add to basket" — £45.17 In stock
• [58] Full Moon over Noah’s Ark · [60] button "Add to basket" — £49.43 In stock
```

Après un tri ou un déplacement, la réponse montre `↕ nouvel ordre :` suivi de la liste dans le nouvel ordre.
Sur une page trop longue pour le budget, les contrôles et les liens de pagination (suivant, plus, ›…) sont
toujours gardés.

## Pourquoi c'est rapide

- **Attentes au plus juste** : une frame affichée, puis calme du DOM (20 ms), requêtes fetch/XHR terminées,
  timers de l'action écoulés. Les timers courts (≤ 1 s) déclenchés par une action partent **immédiatement**,
  les animations CSS sont coupées (`prefers-reduced-motion` + durées à 0).
- **Indicateurs de chargement** : un spinner, « Loading… », `aria-busy` ou une barre de progression apparus
  après l'action font attendre (jusqu'à 15 s) ; si seul un timer long de l'action reste en attente pendant
  ce chargement, il est déclenché tout de suite (un chargement simulé de 5 s prend ~0 s).
- **Navigation détectée exactement** (API `navigate`, envoi de formulaire) au lieu de délais fixes.
- **Un appel = toute la tâche** grâce aux cibles par libellé et à l'attente automatique des éléments.
- **Lecture parallèle** dans des onglets préparés à l'avance, **sans JS** (repli avec JS si la page est vide).
- Chromium **préchauffé** au démarrage du serveur.

## Autres mesures

Voir [BENCHMARK.md](BENCHMARK.md) ; à relancer avec `python3 bench/compare.py <ancien_binaire> <nouveau_binaire>`.

| Scénario | Exécution v1 → v2 | Appels | Caractères renvoyés |
|---|---|---|---|
| Boutique démo : recherche + 3 filtres | 543 → **33 ms (×16)** | 2 → 1 | 854 → 799 |
| Wikipédia : recherche + lecture | 751 → 570 ms | 3 → 1 | 24 177 → **4 804** |
| Lire 5 articles | 1 483 → **459 ms** | 10 → 1 | 66 897 → **8 118** |

`python3 bench/tasks.py` : 10 tâches complexes sur de vrais sites (pagination, app React, spinner,
champ activé à retardement, alertes, tableau trié, cadres, Wikipédia multi-sauts), **10/10 en un appel chacune**.

`DOMLITE_TRACE=1` affiche la durée de chaque phase (navigation, attente, scan).

## Limites connues

- Iframes d'une autre origine non indexées (pubs, widgets de paiement).
- Un `<select>` maison (div) se pilote avec `click`, pas `select`.
- Les timers ≤ 1 s créés par une action partent **immédiatement** : une action « annulable pendant 1 s »
  (suppression avec « Annuler ») est validée avant l'appel suivant ; pour annuler, le faire dans le même `act`.
- `click` / `fill` sur un élément désactivé : attente de 3 s qu'il s'active, puis échec (`✗ [id] désactivé`) ;
  `fill` sur un champ en lecture seule : échec immédiat.
- L'attente suit les timers ≤ 1 s créés par l'action et les requêtes < 2 s ; un rendu plus lent se
  récupère avec `wait texte` ou `observe`.
- Le serveur s'arrête proprement sur SIGTERM / Ctrl+C (Chromium et profil temporaire compris) ; sous Linux,
  Chromium meurt aussi si domlite est tué brutalement.
- Quand le site lui-même est lent (ex. le moteur de recherche de Wikipédia, ~400 ms), c'est lui le plancher.
- Les identifiants repartent de 1 à chaque nouvelle page (l'en-tête `# titre — url` le signale).
