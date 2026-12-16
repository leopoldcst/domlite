# Benchmarks domlite — 15/12/2026

Mêmes scénarios, même machine. Temps = exécution des outils seulement (horloge de la page pour le
navigateur intégré, `curl` pour domlite via son API HTTP). Le temps de réflexion du modèle entre deux
allers-retours n'est pas compté : en pratique il pèse plusieurs secondes par aller-retour, donc le
**nombre d'allers-retours** compte autant que les millisecondes.

## Scénario 1 — boutique démo (localhost)
Ouvrir la page, chercher « chaussures », catégorie Livres, cocher « En stock », appliquer, lire les résultats.

| | Navigateur intégré | domlite |
|---|---|---|
| Allers-retours | 4 (lecture, recherche de la case, actions + relecture, texte) | **2** (goto, act) |
| Temps d'exécution | 1 073 ms | **~535 ms** (113 + 421, stable sur 3 essais) |
| Caractères renvoyés à l'IA | 2 875 | **854** (×3,4 moins) |
| Éléments manqués | case à cocher stylée, bouton « Voir plus » (div), panier (shadow DOM) | aucun |
| Boutons « Ajouter au panier » | 3 identiques, sans contexte → lecture du texte en plus | contexte inclus ‹chaussures n°1 — 10 €› |

## Scénario 2 — Wikipédia FR
Depuis l'accueil, rechercher « Rust (langage) », lire les 3 000 premiers caractères de l'article.

| | Navigateur intégré | domlite |
|---|---|---|
| Allers-retours | 6 réels (3 sans erreur) | **3** |
| Temps d'exécution | ~4,7 s réels (3,9 s sans erreur, dont 1 s d'attente fixe) | **0,9 à 1,1 s** à chaud (1,8 s au 1er essai) |
| Échecs | lecture avant la fin de la navigation ; Entrée sans effet (focus) ; clic refusé (bouton hors écran) | aucun |
| Caractères renvoyés à l'IA | ≈ 22 000 réels, ≈ 10 000 sans erreur | **25 677** (index accueil 9 926 + index article 12 711 + texte 3 040) |

## Ce qu'on en tire
- domlite est **2 à 4× plus rapide** en exécution et divise par 2 le nombre d'allers-retours, surtout
  grâce aux actions groupées, aux attentes événementielles et aux clics directs (pas d'échec « hors écran »).
- Sur une page simple il envoie **3× moins** de texte. **Mais sur une grosse page (Wikipédia) il en
  envoie plus** : il liste les 276–300 éléments de toute la page, alors que `read_page` ne renvoie que
  ceux de la zone visible, et après une navigation il renvoie l'index complet de la nouvelle page.
- Piste : après un `goto` ou une navigation, ne renvoyer que les éléments de la zone visible
  (+ formulaires) avec un compteur « +N autres (index filter=…) », le reste restant dans le cache.


---

# domlite v2 vs v1 (et vs navigateur intégré)

`python3 bench/compare.py <v1> <v2>` : médiane de 5 essais après une chauffe, résultat vérifié à chaque essai.
v1 = version précédente (ids seulement, une étape par appel). v2 = version actuelle (tâche entière en un appel).

| Scénario | Exécution v1 → v2 | Appels | Caractères | Total estimé* |
|---|---|---|---|---|
| S1 Boutique démo : recherche + 3 filtres + résultats | 541 → **33 ms (×16,3)** | 2 → **1** | 854 → 799 | 4,5 → 2,0 s (×2,2) |
| S2 Wikipédia : recherche depuis l'accueil + lecture | 929 → 522 ms (×1,8) | 3 → **1** | 24 177 → **4 804** (×5) | 6,9 → 2,5 s (×2,7) |
| S3 Lire 5 articles Wikipédia | 1 485 → **314 ms (×4,7)** | 10 → **1** | 66 897 → **8 118** (×8) | 21,5 → 2,3 s (**×9,3**) |
| S4 Démo : menu → page Nouveautés → code | 533 → **33 ms (×16,0)** | 4 → **1** | 779 → 293 | 8,5 → 2,0 s (×4,2) |
| S5 Page dynamique : charger + lire | 247 → **17 ms (×14,8)** | 3 → **1** | 822 → 586 | 6,2 → 2,0 s (×3,1) |

Temps au-dessus du plancher réseau (curl) : S2 504 → 97 ms (×5,2) · S3 1 371 → 200 ms (×6,9).

\* exécution + appels × 2 s (un aller-retour du modèle, hypothèse prudente ; il grossit avec le texte à lire).

Par rapport au navigateur intégré (mesures du haut de ce fichier) :

| Scénario | Navigateur intégré | domlite v2 | Gain exécution | Gain total estimé |
|---|---|---|---|---|
| S1 démo | 4 appels · 1 073 ms · 2 875 car. · 3 éléments invisibles | 1 appel · 33 ms · 799 car. | **×32** | ×4,5 |
| S2 Wikipédia | 6 appels (3 erreurs) · ~4,7 s · ≈22 000 car. | 1 appel · 570 ms · 4 804 car. | **×8** | ×6,4 |

## Où part le temps maintenant

- **S1** (tout est local) : 33 ms pour charger la page, faire 4 actions, attendre le rendu et calculer le diff.
  Avant : 105 ms + 388 ms d'attentes fixes (calme de 100 ms + timer de 300 ms de la page, désormais avancé).
- **S2** : le réseau de Wikipédia domine — l'accueil (~70–170 ms) et surtout le moteur de recherche
  (~400 ms côté serveur, mesuré avec curl). Le moteur ajoute ~30 ms.
- **S3** : 5 pages en parallèle sans JS ≈ le temps de la plus lente (~190 ms réseau chacune).
- Le reste du temps total est l'aller-retour du modèle : passer de 2–10 appels à **1** est le plus gros gain réel,
  et lire 5 à 8× moins de texte accélère chaque aller-retour.


---

# domlite vs agent-browser (Vercel) et Playwright MCP (Microsoft) — 15/12/2026

`python3 bench/rivals.py <node_modules>` avec `agent-browser@0.45.1` et `@playwright/mcp@0.0.87`.
Même machine, même Chromium (chrome-headless-shell de Playwright), médiane de 5 essais après une chauffe,
résultat vérifié à chaque essai. Chaque outil est utilisé de deux façons :

- **typique** : comme un agent qui suit la doc de l'outil (lire la page, puis agir avec les refs) ;
  si le résultat n'est pas visible, l'agent attend et relit (appels comptés) ;
- **1 appel** : le meilleur cas, toute la tâche dans un seul appel (`act` domlite, `batch` agent-browser,
  `browser_run_code_unsafe` Playwright avec du code Playwright écrit à la main).

Case : appels (allers-retours du modèle) · temps d'exécution des outils · caractères renvoyés au modèle.
Le plus rapide de chaque ligne est en gras.

| Scénario | Mode | domlite | agent-browser (Vercel) | Playwright MCP (Microsoft) |
|---|---|---|---|---|
| S1 Boutique : recherche + 3 filtres | 1 appel | 1 · **33 ms** · 813 car. | 1 · 1 585 ms · 1 874 car. | 1 · 1 574 ms · 834 car. |
| S1 Boutique : recherche + 3 filtres | typique | 2 · **33 ms** · 885 car. | 2 · 1 679 ms · 2 578 car. | 4 · 898 ms · 3 892 car. |
| S2 Wikipédia : recherche + lecture | 1 appel | 1 · 1 029 ms · 4 705 car. | 1 · **841 ms** · 45 428 car. | 1 · 1 177 ms · 2 037 car. |
| S2 Wikipédia : recherche + lecture | typique | 2 · 1 073 ms · 7 529 car. | 2 · **983 ms** · 57 717 car. | 5 · 3 053 ms · 371 930 car. |
| S3 Lire 5 articles | 1 appel | 1 · **458 ms** · 8 118 car. | 1 · 1 657 ms · 258 160 car. | 1 · 1 206 ms · 8 594 car. |
| S3 Lire 5 articles | typique | 5 · 2 182 ms · 23 103 car. | 5 · **2 066 ms** · 198 812 car. | 10 · 3 317 ms · 1 172 396 car. |
| S4 Parcours 2 pages + alerte JS | 1 appel | 1 · **50 ms** · 293 car. | ✗ message de l'alerte perdu | 1 · 937 ms · 902 car. |
| S4 Parcours 2 pages + alerte JS | typique | 4 · **67 ms** · 812 car. | ✗ message de l'alerte perdu | 7 · 1 443 ms · 4 643 car. |
| S5 Page dynamique (fetch) | 1 appel | 1 · **32 ms** · 606 car. | 1 · 648 ms · 327 car. | 1 · 606 ms · 596 car. |
| S5 Page dynamique (fetch) | typique | 2 · **31 ms** · 608 car. | 2 · 1 284 ms · 372 car. | 5 · 1 623 ms · 2 873 car. |
| S6 Tâche longue : 2 pages, tous les livres | 1 appel | 1 · **250 ms** · 3 113 car. | 1 · 266 ms · 12 702 car. | 1 · 857 ms · 2 013 car. |
| S6 Tâche longue : 2 pages, tous les livres | typique | 3 · **188 ms** · 8 160 car. | 3 · 431 ms · 20 566 car. | 6 · 1 558 ms · 94 761 car. |

Gain de temps de domlite sur le meilleur concurrent (tous modes confondus) :

| Scénario | domlite | meilleur concurrent | gain |
|---|---|---|---|
| S1 Boutique : recherche + 3 filtres | 33 ms | 898 ms (playwright-mcp) | ×27,3 |
| S2 Wikipédia : recherche + lecture | 1029 ms | 841 ms (agent-browser) | ×0,8 |
| S3 Lire 5 articles | 458 ms | 1206 ms (playwright-mcp) | ×2,6 |
| S4 Parcours 2 pages + alerte JS | 50 ms | 937 ms (playwright-mcp) | ×18,7 |
| S5 Page dynamique (fetch) | 31 ms | 606 ms (playwright-mcp) | ×19,4 |
| S6 Tâche longue : 2 pages, tous les livres | 188 ms | 266 ms (agent-browser) | ×1,4 |

## Ce qu'on en tire

- **Pages locales / dynamiques (S1, S4, S5) : 19 à 27× plus rapide** que le meilleur concurrent. Les concurrents attendent des délais
  fixes ou un réseau calme ; domlite attend exactement la fin de la réaction de la page et avance les timers.
- **Pages réseau (S2, S3, S6)** : le site fixe le plancher. domlite gagne ×2,6 sur S3 (lecture parallèle)
  et ×1,4 sur S6, mais **perd sur S2 dans ce passage** (1 029 ms contre 841 ms pour agent-browser) : le moteur
  de recherche de Wikipédia varie de 0,4 à 0,9 s d'un passage à l'autre (domlite a mesuré de 520 à 1 029 ms
  sur cette même tâche). En texte, domlite renvoie **4 à 30× moins** qu'agent-browser (S3 : 8 k contre 258 k).
- **Exactitude** : agent-browser ferme seul les alertes JS (le code promo de S4 n'arrive jamais à l'IA) et
  lit la page avant l'arrivée des résultats de S1 (il faut un `wait --load networkidle` qui coûte ~1,5 s).
  Playwright MCP écrit le premier snapshot dans un fichier : un appel de plus pour le lire, et jusqu'à
  1,1 million de caractères en usage typique (S3).
- **Appels** : en usage typique, Playwright MCP demande 4 à 10 appels là où domlite en demande 1 à 2.
  C'est le vrai coût : chaque appel est un aller-retour du modèle (plusieurs secondes).

# Tâches complexes sur de vrais sites — `python3 bench/tasks.py`

Chacune en **un seul appel** `act`, résultat vérifié, médiane de 3 essais :

| Tâche | Actions | Temps | Caractères |
|---|---|---|---|
| Pagination : tous les livres « Mystery » de books.toscrape (2 pages, 32 livres) | 3 | 167 ms | 3 113 |
| Hacker News : 3 pages d'articles (`pages "More" 3`) | 2 | 616 ms | 15 549 |
| App React (TodoMVC) : 3 tâches, en cocher une, filtre « Active » | 10 | 49 ms | 1 073 |
| Chargement lent (spinner + 5 s, the-internet) | 3 | 166 ms | 394 |
| Contrôles dynamiques : activer un champ (requête + « Wait for it… ») puis le remplir | 4 | 199 ms | 605 |
| Alertes JS : alert, confirm, prompt (messages remontés) | 4 | 156 ms | 578 |
| Tableau : trier par « Due » (en-tête sans lien, clic délégué) | 2 | 153 ms | 972 |
| Cadres imbriqués (frameset) : lire les 4 cadres | 2 | 384 ms | 260 |
| Liste déroulante + cases à cocher (2 pages) | 4 | 317 ms | 533 |
| Wikipédia : recherche, suivre un lien de l'article, lire | 5 | 700 ms | 3 749 |

**10/10 réussies.** Ce que ces tâches ont fait corriger ou ajouter :

| Problème rencontré | Correction |
|---|---|
| Produits rendus en 3 lignes, en-têtes `## form`/`## page` qui alternent, liens image + titre en double | **items de liste** : une ligne par carte/résultat/ligne, liens en double fusionnés |
| Pagination : un appel par page | `pages "next" N` / `pages scroll N` : tous les items en un appel, arrêt automatique |
| Lien « next » coupé par le budget sur les pages longues | liens de pagination toujours gardés |
| Spinner de 5 s : le moteur rendait la main pendant « Loading… » | attente des indicateurs de chargement + **avance du timer long** (5 s → ~0 s) |
| Champ désactivé jusqu'à une requête | les actions attendent qu'un élément redevienne actif |
| Cases TodoMVC invisibles (`opacity: 0`) et sans libellé | cases transparentes indexées, libellé tiré du conteneur |
| Champ ciblé par son placeholder alors que l'`aria-label` diffère | ciblage aussi par placeholder, title, name, rôle (« champ », « bouton »…) |
| En-tête de colonne cliquable sans être un lien | `click "texte"` : repli sur l'élément visible portant exactement ce texte |
| Après un tri, l'ordre affiché restait l'ancien | ordre réel de la page suivi ; `↕ nouvel ordre :` après un tri |
| Ligne de tableau : la cellule prise pour l'item | les cellules ne sont jamais des items |
| `text` lu juste après un clic (avant le rendu) ; cadres ignorés | attente avant lecture ; texte des cadres inclus, chargement des cadres attendu |
| **60 Chromium orphelins** après des `kill` du serveur | arrêt propre sur SIGTERM/SIGINT/SIGHUP, `PR_SET_PDEATHSIG` (Linux), nettoyage des profils morts |


# Tâches répétées : toute une liste en un appel — `python3 bench/repeat.py`

Le temps total d'une tâche = exécution + allers-retours du modèle (~2 s chacun). Une fois une tâche faite en
un appel, le seul gain restant est de **ne plus repasser par le modèle à chaque répétition** : `act` accepte
des `{param}` et une liste `args`, et rejoue la démarche pour chaque valeur dans le même appel, en vérifiant
chaque résultat (`check`). Les recettes (`flow_save` / `flow_run` / `domlite run`) font la même chose pour une
démarche enregistrée, réutilisable plus tard sans le modèle.

| Tâche | Mode | Appels | Exécution | Total estimé* |
|---|---|---|---|---|
| R1 Boutique : recherche + filtre pour 10 produits | v1 (avant) : 2 appels par tâche | 20 | ~5 500 ms | 45,5 s |
| | v2 : 1 tâche par appel | 10 | 533 ms | 20,5 s |
| | **v2 : liste en 1 appel** | **1** | 517 ms | **2,5 s (×18,1 vs v1)** |
| R2 books.toscrape : livres de 5 catégories | v2 : 1 tâche par appel | 5 | 832 ms | 10,8 s |
| | **v2 : liste en 1 appel** | **1** | 800 ms | **2,8 s (×3,9)** |

\* exécution + appels × 2 s. Médiane de 3 essais, chaque répétition vérifiée (10/10 et 5/5).
La ligne v1 reprend la mesure v1 de S1 plus haut (2 appels, ~550 ms) : le binaire v1 n'existe plus.
En ligne de commande, sans modèle du tout : `domlite run cherche produit=bottes -- produit=chapeaux`
→ 306 ms au total, démarrage de Chromium compris.


# Où part encore le temps — analyse phase par phase (15/12/2026, soir)

`DOMLITE_TRACE=1` découpe maintenant chaque appel en **aller** (attente avant que la page exécute l'appel),
**js** (travail dans la page) et **retour** (transfert CDP), le `settle` par motif (`dom`, `net`, `frame`,
`timer`…), le scan (`observe` / `apply`) et chaque lecture de `read` (navigation / lecture).

## Ce que la trace a montré, et ce qui a été corrigé

| Phase | Mesure avant | Cause | Correction | Après |
|---|---|---|---|---|
| Début de chaque lot d'actions (`markLoaders`) | 18–23 ms sur un article Wikipédia, 7 ms sur l'accueil | XPath `translate()` sur tous les nœuds texte pour trouver « Loading… » | pré-filtre sur `textContent` (une regex), parcours des nœuds texte seulement si un mot de chargement figure dans la page | ~1 ms |
| `settle` : attente d'une frame | 0–16 ms à chaque settle (vsync), jusqu'à 100 ms après une navigation | `requestAnimationFrame` attendu systématiquement | l'agent suit les rAF en attente et les IntersectionObserver / ResizeObserver ; sans eux, pas d'attente de frame | S5 33 → 16 ms, S4 50 → 37 ms |
| `read` : navigation | Python (article de 150 Ko compressés) 330–390 ms, curl 150 ms | l'onglet produit des frames pendant le parsing (mises en page successives) | onglets de lecture créés avec `enableBeginFrameControl` (aucune frame spontanée) | 120–145 ms |
| `read` : lecture du texte | 33–157 ms par page (mise en page complète de l'article, parfois deux fois) | `shown()` forçait une mise en page avant le masquage du bruit, puis `innerText` une seconde ; Chromium met aussi la page en page à la fin du chargement | page masquée dès le début du document (feuille adoptée), racine choisie sans mise en page, bruit + hors racine + **fin non lue** masqués avant `innerText` : on ne met en page que ce qu'on lit. Le reste est estimé (`…(~N caractères restants…)`, à 5–20 % près) | 15–45 ms |
| `read` : appels | 3 allers-retours (JS coupé, texte, titre) + réinjection de l'agent | — | JS coupé à la préparation des onglets de réserve ; agent + texte + titre en un appel | 1 aller-retour |
| Scan (`observe`) : transfert | 143 Ko, ~20 ms de retour sur l'article Rust | CDP sérialise les objets un par un et écrit chaque caractère accentué en `é` (6 octets) ; ~25 ms par Mo, ×6 pour les accents, tube ou WebSocket c'est pareil (mesuré) | index renvoyé en chaîne JSON, texte d'item envoyé une fois par item au lieu d'une fois par élément | 93 Ko, 13–17 ms |
| Scan : JS | 40–60 ms au premier scan d'un article (1 036 éléments), 25–35 ms à chaud | réparti : API DOM (`innerText`, `getBoundingClientRect` ~4 ms chacun), regex sur le texte de paragraphes entiers, `WeakRef` recréés à chaque scan | préfixe de 800 caractères pour le texte d'item, rectangle réutilisé, `:invalid` limité aux contrôles, `WeakRef` créé une fois | ~5 % ; options V8 (`--always-sparkplug`, `--no-lazy-feedback-allocation`) : aucun gain mesurable |

## Correction d'exactitude trouvée en chemin

Sur S2, la navigation lancée par `press Enter` pouvait changer de document *pendant* l'appel `disarm` : l'agent
du nouveau document répondait « pas de navigation », et `text` lisait l'article à moitié chargé
(7 315 caractères restants au lieu de 41 557, 952 éléments au lieu de 1 036). La course existait dans
l'ancienne version (observée 1 fois), elle devenait plus fréquente une fois le reste accéléré. Après une
touche, une frappe ou un vrai clic, le moteur consulte maintenant aussi les événements CDP du cadre principal :
24/24 essais corrects.

Deuxième défaut trouvé en comparant les sorties de `read` : le texte peut être lu **avant l'arrivée des
feuilles de style** (MDN : « Widely available » au lieu de « WIDELY AVAILABLE » affiché, `text-transform` ;
Le Monde : un bloc normalement masqué apparaît). L'ancienne version n'y échappait que par chance (la mise en
page automatique retardait la lecture). Les onglets de lecture attendent maintenant que plus aucune feuille
ne soit en attente, ou l'événement `load`, au plus 3 s. Coût : ~20 ms sur S3.

## Résultat : ancienne version → nouvelle, même mode (1 appel), même machine

Médiane de 7 essais, deux passages alternés, résultat vérifié à chaque essai :

| Scénario | avant | après | gain |
|---|---|---|---|
| S1 Boutique : recherche + 3 filtres | 33–48 ms | **30 ms** | ×1,1–1,6 |
| S2 Wikipédia : recherche + lecture | 961–983 ms | **918–925 ms** | ×1,05 (réseau ; et sans lecture d'article à moitié chargé) |
| S3 Lire 5 articles | 438–444 ms | **210–212 ms** | **×2,1** |
| S4 Parcours 2 pages + alerte | 49–50 ms | **41 ms** | ×1,2 |
| S5 Page dynamique (fetch) | 33 ms | **16–17 ms** | **×2** |
| S3 « typique » (5 × `goto` + `text`) | 2 665 ms | **2 367 ms** | ×1,13 |
| R1 Boutique, liste de 10 produits en 1 appel | 517 ms | **321 ms** | ×1,6 |
| R2 books.toscrape, 5 catégories en 1 appel | 800 ms | **650 ms** | ×1,2 |

`bench/tasks.py` : 10/10 tâches réussies.

## Face aux concurrents — `python3 bench/rivals.py`, mêmes versions qu'au-dessus

agent-browser 0.45.1 et @playwright/mcp 0.0.87, même Chromium, médiane de 5 essais. Meilleur temps de chaque outil
(tous modes) :

| Scénario | domlite | agent-browser | Playwright MCP | domlite vs meilleur concurrent |
|---|---|---|---|---|
| S1 Boutique | **29 ms** | 1 533 ms | 945 ms | ×33 |
| S2 Wikipédia | 882 ms | **842 ms** | 1 201 ms | ×0,95 |
| S3 Lire 5 articles | **166 ms** | 1 659 ms | 1 117 ms | **×6,7** (avant : ×2,6) |
| S4 Parcours + alerte JS | **37 ms** | ✗ alerte perdue | 925 ms | ×25 |
| S5 Page dynamique | **18 ms** | 649 ms | 599 ms | ×33 |
| S6 2 pages, tous les livres | **163 ms** | 284 ms | 840 ms | ×1,7 |

S2 reste à égalité avec agent-browser (±5 %, le moteur de recherche de Wikipédia varie de 0,4 à 0,9 s), mais
pas à travail égal : agent-browser lit `main` dès l'événement `load` et renvoie 45 000 caractères sans index ;
domlite attend que les scripts de Wikipédia aient fini de modifier l'article puis renvoie l'index de la nouvelle
page (4 700 caractères au total).

## Ce qui reste, et pourquoi on n'y touche pas

- **S2 Wikipédia (~850 ms)** : ~150 ms d'accueil + ~450 ms de recherche côté serveur (redirection vers l'article)
  sont du réseau ; ~100–150 ms de `settle` attendent les modules JS de Wikipédia qui modifient l'article
  (références, boutons des sections) — les ignorer ferait renvoyer un index incomplet ; ~25–30 ms d'« aller »
  quand on remplit le champ juste après DOMContentLoaded (le fil principal exécute les scripts de la page).
- **Navigation locale ~10 ms** (3,5 ms jusqu'à la réponse de `Page.navigate`) : plancher, aucune option de
  Chromium testée (`RenderDocument`, `BackForwardCache`, `--process-per-site`) n'y change rien.
- **Frames sans limite** (`--disable-frame-rate-limit`) donnerait le même gain que le suivi des rAF, mais une page
  animée en boucle ferait tourner un cœur à 100 % : écarté.

## `settle` attend aussi les scripts et feuilles de style ajoutés à la page

Un routeur d'application monopage charge souvent le code de la page suivante par une balise `<script src>`
ajoutée à la volée, sans `fetch` ni XHR. `settle` ne voyait donc rien en cours et rendait l'ancienne page. Les
`<script src>` et `<link rel=stylesheet>` ajoutés après le chargement comptent maintenant comme des requêtes
en cours jusqu'à `load` / `error`, avec la même limite de 2 s que les autres requêtes (`src/agent.js`, `trackRes`).

| Cas | Avant | Après |
|---|---|---|
| `demo/spa.html` (module chargé en 300 ms) : clic puis lecture | 0/4 correct, ~16 ms (rend l'accueil) | 4/4 correct, ~346 ms |
| Accueil de Wikipédia | 265 éléments, ~127 ms : menu « Apparence » manquant (8 boutons radio rendus par un module) | 273 éléments, ~288 ms (comme v0) |
| S1–S5, `tasks.py` (10/10), `repeat.py`, S2 ×12 | — | inchangés, tous ✓ |

Le suivi des rAF (plus haut) avait fait perdre ce menu sur Wikipédia ; la v0 l'attrapait seulement parce que son
`settle` attendait toujours une frame. GitHub et BBC varient de ±400 ms d'un essai à l'autre (textes
« Loading… », DOM qui bouge) dans les deux versions, sans lien avec ce changement.


# Nouvelle passe — 15/12/2026 (nuit) : `python3 bench/ab.py <ancien> <nouveau> --sites`

A/B des deux binaires dans le même mode (tâche entière en 1 appel), passages alternés, résultat vérifié.
Sur S1–S5 il ne reste presque rien à gagner (pages locales au plancher, S2/S3 bornés par le réseau) ;
les gains sont sur les **grosses pages** et les **vrais sites** (traqueurs, faux indicateurs de chargement).

| Cas | avant | après | gain |
|---|---|---|---|
| `goto` Le Monde | 2 330 ms | **662 ms** | **×3,5** |
| `goto` Le Figaro | 2 534 ms | **725 ms** | **×3,5** |
| `goto` Marmiton | 550 ms | 317 ms | ×1,7 |
| `goto` Allociné | 526 ms | 386 ms | ×1,4 |
| `goto` Le Parisien | 1 143 ms | 845 ms | ×1,35 |
| G1 gros article (1 036 éléments) : 7 actions par libellé — JS du moteur | 192–232 ms | **100–148 ms** | −35 à −48 % |
| `fill "…"` sur ce gros article (après une autre action) | ~32 ms | ~4,5 ms | ×7 |
| Scan complet de l'article (à chaud) | 29–31 ms | ~21 ms | −30 % |
| Retour de l'index de l'article (89 Ko) | 14,7 ms | 5,5 ms | ×2,7 |
| S1–S5, `tasks.py` (10/10), `repeat.py` | — | inchangés (±5 %), tous ✓ | |

Le total de G1 varie de ×1,0 à ×1,6 d'un passage à l'autre : une fois le moteur plus rapide, c'est la page
elle-même (suggestions de recherche de Wikipédia) qui fixe la fin de l'attente.

## Ce qui a été changé

| Constat (mesuré) | Correction |
|---|---|
| CDP renvoie lentement les chaînes à échapper : 100 000 caractères de français en 19 ms, 5,8 ms une fois les accents échappés, 2,3 ms en ASCII pur ; l'index JSON (guillemets + accents) est le pire cas | sortie de l'agent toujours en JSON, en **base64 de l'UTF-8** au-delà de 512 caractères (`out` dans agent.js, `unpack` dans engine.rs) |
| Même chose dans l'autre sens : évaluer l'agent (58 Ko, accents dans les commentaires et chaînes) coûte 3,4 ms, 1,4 ms en ASCII. Échapper au niveau du transport est pire (12 ms) : c'est le traitement de la source par V8 qui coûte | source de l'agent convertie une fois en ASCII pur (`\uXXXX`) au démarrage |
| Chaque action ciblée par libellé refaisait un scan complet dès que le DOM avait bougé (31–35 ms sur l'article) | **chemin rapide** : on ne compare que les libellés, la visibilité n'est vérifiée que pour les candidats ; même choix que le scan complet (score ≥ 2, bonus écran, ordre du document), qui ne reste nécessaire que pour `#n`, les liens en double d'un même item et les correspondances faibles. Pendant qu'une page se charge, le scan complet n'est refait qu'une fois toutes les 100 ms |
| `labelOf` normalisait jusqu'à 5 fois la même chaîne ; `fold` faisait une décomposition NFD même en ASCII ; le repli sur les attributs repliait 6 attributs souvent vides | une normalisation par étape, NFD seulement s'il y a des caractères non ASCII, attributs vides ignorés |
| `a.host` analyse l'URL (1,9 ms pour les 1 163 liens de l'article) ; dédoublonnage des liens d'un item même pour un item d'un seul élément | hôte de l'URL de base pour une adresse relative (repli exact pour `//`, `\\`, schéma, blancs) ; dédoublonnage seulement à partir de 2 éléments |
| `markLoaders` (début de chaque lot, chaque touche) : 3,7 ms sur l'article, presque tout dans le sélecteur `[class*=… i]` | candidats mis en cache tant qu'aucune mutation n'est arrivée (mutations en attente vidées avec `takeRecords` ; `aria-busy` et `id` ajoutés aux attributs observés) |
| Le Monde / Le Figaro : `settle` passait 1 à 1,5 s dans l'état « chargement » à cause d'un indicateur qui ne finit jamais : `div.loader` dans un emplacement publicitaire (`dfp-slot … adm-ad-loading`), lecteur vidéo `aria-busy` 5 écrans plus bas | indicateurs ignorés dans un emplacement pub ou un lecteur vidéo (régies et médias sont bloqués) ; l'attente « tant que la page vit » ne vaut que pour un indicateur à moins de 2 écrans du haut. L'avance des timers longs (spinner de 5 s) est inchangée |
| Doctolib : ~250 `<script>` ajoutés puis retirés du `<head>` en 2,5 s (chargeur qui réessaie) : le DOM n'était jamais « calme » | ajouter / retirer un nœud jamais affiché (`script`, `meta`, `noscript`, `template`, `link` hors feuille de style) ne compte plus comme activité ; son chargement compte toujours comme requête |
| Tag Manager, Index Exchange, LiveRamp, ID5, Lotame, Mediarithmics, Pubstack… : réseau et JS sans effet sur le contenu | ajoutés à la liste de blocage (pas les gestionnaires de consentement ni l'A/B testing). Motifs **ancrés sur le nom d'hôte** : `media.net` bloquait aussi `socialmedia.network` et toute adresse contenant ce texte (vérifié : `cdn.media.net` bloqué, `socialmedia.network` non) |
| Le Parisien : 1 fois sur 8, `goto` rendait la main avant l'initialisation des carrousels (−74 boutons), qui a lieu ~40 ms après `load` ; la page devenue plus calme rendait la course plus fréquente | `settle` attend aussi `load` (borné par la même limite ; sans effet sur une page déjà chargée) : 8/8 complets, sans coût mesurable sur 14 sites |

## Exactitude

- Index complet (JSON de chaque élément) **identique** avant/après sur Wikipédia, Hacker News, books.toscrape,
  the-internet, GitHub, TodoMVC et la démo (les différences sur Le Monde ne sont que son carrousel qui tourne).
- Cibles identiques sur G1 ; seul l'identifiant rapporté peut différer sur une page neuve (`→ [1]` au lieu de
  `→ [3]` : le chemin rapide numérote la cible avant le reste ; les numéros restent stables et valides).
- Le Parisien : 580 éléments au lieu de 590, toujours — les 10 manquants sont un carrousel injecté par Tag
  Manager, désormais bloqué. Le Figaro : 493 au lieu de 503 une fois sur 4 en A/B (deux Chromium en parallèle),
  jamais en 16 essais seuls.

## Essayé sans effet

- Options V8 sur le premier scan d'un document (`--always-sparkplug`, `--no-lazy-feedback-allocation`,
  `--invocation-count-for-maglev`) : dans le bruit. Le premier scan d'un gros article reste ~40 ms contre ~26 ms
  ensuite (code pas encore optimisé dans le nouveau document).

## Pistes restantes

- Beaucoup de sites renvoient 0 élément au navigateur sans interface (NYTimes, Reuters, Tripadvisor, IMDb,
  SeLoger, Libération… sur 25 sites testés) : c'est aujourd'hui la première cause d'échec sur le web réel.
- Pages dont le DOM ne se calme jamais (IKEA ~2,1 s, LinkedIn ~1 s) : `settle` va jusqu'à sa limite.


# Passe de vérification — 16/12/2026 : pages pièges, concurrents, A/B

## Bugs trouvés et corrigés

Pages de test faites exprès (navigation différée, libellés ambigus, champs désactivés, timers, touches…) :

| Cas | Avant | Après |
|---|---|---|
| `click` qui navigue **par un timer** (`setTimeout(() => location.href = …)`), puis `fill "Nom"` / `click` / `text` sur la page suivante | **`✓ 4/4`** alors que les 3 dernières actions n'avaient **jamais été exécutées** (le document changeait pendant l'attente de la cible ; Rust comptait tout le lot comme réussi) | la navigation est détectée avant chaque action et pendant l'attente d'une cible : la suite s'exécute sur la nouvelle page (`✓ 4/4`, « Bonjour Léo » lu). Si le document change quand même en plein lot : `✗ … résultat des actions inconnu`, jamais `✓` |
| `eval` juste après une action | lisait l'état **avant** la réaction de la page (« rien » au lieu de « réseau lent ») ; `text` attendait, lui | `eval` attend comme `text` que la page ait fini de réagir |
| `press F5`, `press F12`, `press CapsLock` | **tapait le texte** « F5 » dans le champ actif ; `press Insert` : erreur CDP obscure | F1–F24, Insert, ContextMenu connus ; un nom de touche inconnu de plusieurs caractères n'est jamais tapé comme texte |
| `click` / `fill` sur un élément `disabled` | 3 s d'attente puis **`✓`** (clic sans effet ; `fill` écrivait dans le champ désactivé) | `✗ [id] désactivé (toujours inactif après 3 s)` ; l'attente reste (champ activé après une requête : inchangé) |
| `fill` / `type` sur un champ `readonly` | écrivait la valeur, `✓` | `✗ [id] en lecture seule` |
| `fill "X" "  texte "` | espaces entre guillemets supprimés | gardés (sauf `« … »`, où l'espace typographique n'est pas du contenu) |
| `focus` / `scroll` vers un élément désactivé | 3 s d'attente inutiles | immédiat |

Vérifiés corrects sans changement : liens, `location.href` synchrone, formulaire GET, `pushState`, `window.open` /
`target=_blank` gardés dans l'onglet, `confirm` / `prompt` / `alert` au chargement remontés, libellés ambigus
(« Supprimer » vs « Supprimer tout », bouton caché de même libellé, `#2`, `aria-label`, `«…»`, guillemets dans le
libellé), shadow DOM ouvert **et fermé**, iframe de même origine, select simple et multiple, radio,
`aria-labelledby`, `contenteditable`, number/date, page dont le DOM ne se calme jamais (horloge à 16 ms : 4 ms),
diff `+ - ~ ↕`, appels concurrents (sérialisés), 404, boucle de redirections, port interdit, domaine inexistant.

## Non-régression

- `bench/tasks.py` : 10/10 avant et après ; A/B alterné ancien/nouveau binaire sur ces 10 tâches (8 essais pour les
  plus bruitées) : temps identiques au bruit réseau près.
- `bench/ab.py --sites` : S1–S5 à ±2 %, tous ✓ ; même nombre d'éléments sur 6 sites sur 7. IKEA : 312 ou 316 selon
  l'essai **pour les deux binaires** (bandeau de cookies affiché ~3 s après le chargement, puis refusé
  automatiquement : course côté site, pas une régression).
- `cargo test` : tests du parseur ajoutés (touches nommées, espaces entre guillemets).

## Concurrents, mesurés à nouveau (agent-browser 0.45.1, @playwright/mcp 0.0.87)

Médiane de 3 essais, meilleur mode de chaque outil : S1 domlite 47 ms · agent-browser 1 615 ms · Playwright MCP
1 166 ms ; S3 233 ms · 1 598 ms · 1 124 ms ; S4 39 ms · ✗ alerte perdue · 1 083 ms ; S5 18 ms · 650 ms · 617 ms ;
S2 1 133 ms · **901 ms** · 1 159 ms ; S6 293 ms · **233 ms** · 781 ms (réseau : S2 et S6 varient de ±30 % d'un passage
à l'autre).

**Nuance sur S1** : `rivals.py` fait attendre agent-browser avec `wait --load networkidle` (≥ 500 ms d'inactivité
imposée). Avec `wait --text 'chaussures n°1'`, plus juste, agent-browser fait S1 en **590–850 ms** (4 essais) : domlite
reste ~×15–20 plus rapide, pas ×33. Une partie de l'écart vient aussi de l'**avance des timers** : le timer de 300 ms
de la démo part tout de suite chez domlite, les concurrents l'attendent vraiment.

Index sur 14 vrais sites (`goto` domlite contre `open` + `snapshot -i` agent-browser) : domlite renvoie 2 200 à
3 800 caractères par page (budget), agent-browser 7 000 à 66 000 (Wikipédia, MDN) ; temps de chargement comparables
(le réseau domine), domlite plus lent sur GitHub (3,5 s contre 1,9 s une fois, 1,1 s ensuite) et HN (serveur lent
pour les deux). Le Monde / BBC : agent-browser ne voit que la fenêtre de consentement (6–8 refs), domlite la page.

## Limites constatées (non corrigées : choix de conception)

- **Avance des timers** : un timer ≤ 1 s créé par une action part immédiatement. Une suppression « annulable
  pendant 0,8 s » est donc validée avant que l'agent puisse cliquer « Annuler » dans un appel suivant (dans le même
  lot, l'annulation passe). Une page qui mesure le temps écoulé voit ~1 ms au lieu de 400 ms (`Date.now()` n'est pas
  avancé).
- Un `goto` ou une URL de `read` qui ne répond jamais bloque 60 s (`read` attend la plus lente des pages).
- `goto` d'une réponse JSON : « 0 éléments », contenu visible seulement avec `text` ou `net`.
- `<input type=range>` : pas visé par `fill` (proposé dans « proches »).
