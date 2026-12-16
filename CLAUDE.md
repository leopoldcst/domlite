# domlite

Moteur Rust qui pilote Chromium (CDP) pour des agents IA : index compact des éléments interactifs,
diffs via MutationObserver, actions groupées (une tâche = un appel `act`), attentes événementielles,
filtrage des ressources, lecture parallèle (`read`), capture JSON (`net`). Interfaces : MCP stdio, HTTP, shell.

## Commandes

```bash
cargo build --release
./target/release/domlite shell            # essais manuels
./target/release/domlite serve --port 7777
./target/release/domlite mcp              # pour Claude Code : claude mcp add domlite -- $PWD/target/release/domlite mcp
python3 bench/compare.py <ancien_binaire> <nouveau_binaire>   # benchmark v1/v2 (sert demo/ sur :8766)
python3 bench/ab.py <ancien_binaire> <nouveau_binaire> --sites   # A/B même mode, alterné : S1–S5, gros article, vrais sites
python3 bench/rivals.py <node_modules>    # vs agent-browser et @playwright/mcp (npm install agent-browser @playwright/mcp)
python3 bench/tasks.py                    # 10 tâches complexes sur de vrais sites, 1 appel chacune, vérifiées
python3 bench/repeat.py                   # tâche répétée sur une liste : 1 appel par tâche vs liste en 1 appel
python3 bench/pieges.py [binaire]         # 45 pages pièges (demo/pieges/), état réel de la page vérifié : doit rester 45/45 (ports : PIEGES_WEB, PIEGES_API) (PIEGES_SEUL="nom" PIEGES_N=5 : un cas, répété)
python3 bench/fuzz.py [binaire] [n] [graine]  # actions aléatoires : index du cache = rescan, fill/check/select reflétés, aucune erreur interne
DOMLITE_TRACE=1 ./target/release/domlite serve                # durée de chaque phase sur stderr (aller/js/retour des appels, settle par motif, scan, read)
DOMLITE_CHROME_ARGS="--flag ..." ./target/release/domlite serve  # options Chromium en plus (essais)
```

Chromium : `--chrome`, `$DOMLITE_CHROME`, sinon `~/.cache/ms-playwright` (headless-shell préféré).

## Structure

- `src/agent.js` — injecté dans chaque document avant les scripts de la page : scan, diff, actions directes,
  ciblage par libellé, `settle`, lecture de texte, capture JSON. Exposé en `window.__domlite`.
- `src/engine.rs` — `Tab` (session CDP : navigate, eval, agent, settle) et `Engine` (cache, act, read_many…).
- `src/render.rs` — cache Rust des éléments et format texte (`[id] rôle "libellé"`, groupes `## zone`, diffs `+ - ~`).
- `src/cdp.rs` — client CDP WebSocket ; `src/browser.rs` — lancement de Chromium.
- `src/flows.rs` — recettes (`flow_save`, `flow_run`, `domlite run`) et rejeu sur une liste de valeurs.
- `src/service.rs` — outils et descriptions MCP ; `src/mcp.rs`, `src/http.rs`, `src/main.rs`.
- `demo/` — pages de test locales ; `bench/` — benchmarks.

## Règles

- Sorties et messages pour l'IA en français, compacts : chaque caractère coûte des tokens.
- Aucune attente fixe : toute attente doit être pilotée par un événement (navigation, DOM, réseau, timers).
- Après un changement de `agent.js` : `node -e "new Function(require('fs').readFileSync('src/agent.js','utf8'))"`,
  puis rebuild (le JS est inclus dans le binaire) et relancer le benchmark.
- Un gain de vitesse ne compte que si le résultat reste correct (le benchmark le vérifie à chaque essai).
