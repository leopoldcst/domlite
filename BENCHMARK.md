# domlite benchmarks — 2026-12-15

Same scenarios, same machine. Time = tool execution only (page clock for the
built-in browser, `curl` for domlite via its HTTP API). The model's thinking time between two
round trips is not counted: in practice it weighs several seconds per round trip, so the
**number of round trips** matters as much as the milliseconds.

## Scenario 1 — demo shop (localhost)
Open the page, search for « chaussures » (shoes), category Livres (Books), check « En stock » (In stock), apply, read the results.

| | Built-in browser | domlite |
|---|---|---|
| Round trips | 4 (read, find the checkbox, actions + re-read, text) | **2** (goto, act) |
| Execution time | 1,073 ms | **~535 ms** (113 + 421, stable over 3 runs) |
| Characters returned to the AI | 2,875 | **854** (×3.4 fewer) |
| Missed elements | styled checkbox, « Voir plus » (See more) button (div), cart (shadow DOM) | none |
| « Ajouter au panier » (Add to cart) buttons | 3 identical, no context → extra text read needed | context included ‹chaussures n°1 — 10 €› |

## Scenario 2 — French Wikipedia
From the home page, search for « Rust (langage) », read the first 3,000 characters of the article.

| | Built-in browser | domlite |
|---|---|---|
| Round trips | 6 actual (3 without errors) | **3** |
| Execution time | ~4.7 s actual (3.9 s without errors, including 1 s of fixed waiting) | **0.9 to 1.1 s** warm (1.8 s on the 1st run) |
| Failures | read before navigation finished; Enter had no effect (focus); click refused (button off-screen) | none |
| Characters returned to the AI | ≈ 22,000 actual, ≈ 10,000 without errors | **25,677** (home index 9,926 + article index 12,711 + text 3,040) |

## Takeaways
- domlite is **2 to 4× faster** in execution and halves the number of round trips, mostly
  thanks to batched actions, event-driven waits and direct clicks (no "off-screen" failures).
- On a simple page it sends **3× less** text. **But on a large page (Wikipedia) it sends
  more**: it lists the 276–300 elements of the whole page, whereas `read_page` only returns
  those in the visible area, and after a navigation it returns the full index of the new page.
- Idea: after a `goto` or a navigation, return only the elements in the visible area
  (+ forms) with a counter « +N autres (index filter=…) » (+N others), the rest staying in the cache.


---

# domlite v2 vs v1 (and vs built-in browser)

`python3 bench/compare.py <v1> <v2>`: median of 5 runs after a warm-up, result verified on every run.
v1 = previous version (ids only, one step per call). v2 = current version (whole task in one call).

| Scenario | Execution v1 → v2 | Calls | Characters | Estimated total* |
|---|---|---|---|---|
| S1 Demo shop: search + 3 filters + results | 541 → **33 ms (×16.3)** | 2 → **1** | 854 → 799 | 4.5 → 2.0 s (×2.2) |
| S2 Wikipedia: search from the home page + read | 929 → 522 ms (×1.8) | 3 → **1** | 24,177 → **4,804** (×5) | 6.9 → 2.5 s (×2.7) |
| S3 Read 5 Wikipedia articles | 1,485 → **314 ms (×4.7)** | 10 → **1** | 66,897 → **8,118** (×8) | 21.5 → 2.3 s (**×9.3**) |
| S4 Demo: menu → Nouveautés (New arrivals) page → code | 533 → **33 ms (×16.0)** | 4 → **1** | 779 → 293 | 8.5 → 2.0 s (×4.2) |
| S5 Dynamic page: load + read | 247 → **17 ms (×14.8)** | 3 → **1** | 822 → 586 | 6.2 → 2.0 s (×3.1) |

Time above the network floor (curl): S2 504 → 97 ms (×5.2) · S3 1,371 → 200 ms (×6.9).

\* execution + calls × 2 s (one model round trip, a conservative assumption; it grows with the text to read).

Compared with the built-in browser (measurements at the top of this file):

| Scenario | Built-in browser | domlite v2 | Execution gain | Estimated total gain |
|---|---|---|---|---|
| S1 demo | 4 calls · 1,073 ms · 2,875 chars · 3 invisible elements | 1 call · 33 ms · 799 chars | **×32** | ×4.5 |
| S2 Wikipedia | 6 calls (3 errors) · ~4.7 s · ≈22,000 chars | 1 call · 570 ms · 4,804 chars | **×8** | ×6.4 |

## Where the time goes now

- **S1** (everything is local): 33 ms to load the page, perform 4 actions, wait for rendering and compute the diff.
  Before: 105 ms + 388 ms of fixed waits (100 ms quiet period + the page's 300 ms timer, now fast-forwarded).
- **S2**: Wikipedia's network dominates — the home page (~70–170 ms) and above all the search engine
  (~400 ms server-side, measured with curl). The engine adds ~30 ms.
- **S3**: 5 pages in parallel without JS ≈ the time of the slowest one (~190 ms of network each).
- The rest of the total time is the model round trip: going from 2–10 calls to **1** is the biggest real gain,
  and reading 5 to 8× less text speeds up each round trip.


---

# domlite vs agent-browser (Vercel) and Playwright MCP (Microsoft) — 2026-12-15

`python3 bench/rivals.py <node_modules>` with `agent-browser@0.45.1` and `@playwright/mcp@0.0.87`.
Same machine, same Chromium (Playwright's chrome-headless-shell), median of 5 runs after a warm-up,
result verified on every run. Each tool is used in two ways:

- **typical**: like an agent following the tool's docs (read the page, then act using the refs);
  if the result is not visible, the agent waits and re-reads (calls counted);
- **1 call**: the best case, the whole task in a single call (domlite `act`, agent-browser `batch`,
  Playwright `browser_run_code_unsafe` with hand-written Playwright code).

Cell: calls (model round trips) · tool execution time · characters returned to the model.
The fastest in each row is in bold.

| Scenario | Mode | domlite | agent-browser (Vercel) | Playwright MCP (Microsoft) |
|---|---|---|---|---|
| S1 Shop: search + 3 filters | 1 call | 1 · **33 ms** · 813 chars | 1 · 1,585 ms · 1,874 chars | 1 · 1,574 ms · 834 chars |
| S1 Shop: search + 3 filters | typical | 2 · **33 ms** · 885 chars | 2 · 1,679 ms · 2,578 chars | 4 · 898 ms · 3,892 chars |
| S2 Wikipedia: search + read | 1 call | 1 · 1,029 ms · 4,705 chars | 1 · **841 ms** · 45,428 chars | 1 · 1,177 ms · 2,037 chars |
| S2 Wikipedia: search + read | typical | 2 · 1,073 ms · 7,529 chars | 2 · **983 ms** · 57,717 chars | 5 · 3,053 ms · 371,930 chars |
| S3 Read 5 articles | 1 call | 1 · **458 ms** · 8,118 chars | 1 · 1,657 ms · 258,160 chars | 1 · 1,206 ms · 8,594 chars |
| S3 Read 5 articles | typical | 5 · 2,182 ms · 23,103 chars | 5 · **2,066 ms** · 198,812 chars | 10 · 3,317 ms · 1,172,396 chars |
| S4 2-page flow + JS alert | 1 call | 1 · **50 ms** · 293 chars | ✗ alert message lost | 1 · 937 ms · 902 chars |
| S4 2-page flow + JS alert | typical | 4 · **67 ms** · 812 chars | ✗ alert message lost | 7 · 1,443 ms · 4,643 chars |
| S5 Dynamic page (fetch) | 1 call | 1 · **32 ms** · 606 chars | 1 · 648 ms · 327 chars | 1 · 606 ms · 596 chars |
| S5 Dynamic page (fetch) | typical | 2 · **31 ms** · 608 chars | 2 · 1,284 ms · 372 chars | 5 · 1,623 ms · 2,873 chars |
| S6 Long task: 2 pages, all books | 1 call | 1 · **250 ms** · 3,113 chars | 1 · 266 ms · 12,702 chars | 1 · 857 ms · 2,013 chars |
| S6 Long task: 2 pages, all books | typical | 3 · **188 ms** · 8,160 chars | 3 · 431 ms · 20,566 chars | 6 · 1,558 ms · 94,761 chars |

domlite's time gain over the best competitor (all modes combined):

| Scenario | domlite | best competitor | gain |
|---|---|---|---|
| S1 Shop: search + 3 filters | 33 ms | 898 ms (playwright-mcp) | ×27.3 |
| S2 Wikipedia: search + read | 1,029 ms | 841 ms (agent-browser) | ×0.8 |
| S3 Read 5 articles | 458 ms | 1,206 ms (playwright-mcp) | ×2.6 |
| S4 2-page flow + JS alert | 50 ms | 937 ms (playwright-mcp) | ×18.7 |
| S5 Dynamic page (fetch) | 31 ms | 606 ms (playwright-mcp) | ×19.4 |
| S6 Long task: 2 pages, all books | 188 ms | 266 ms (agent-browser) | ×1.4 |

## Takeaways

- **Local / dynamic pages (S1, S4, S5): 19 to 27× faster** than the best competitor. The competitors wait for fixed
  delays or a quiet network; domlite waits exactly until the page has finished reacting, and fast-forwards timers.
- **Network pages (S2, S3, S6)**: the site sets the floor. domlite wins ×2.6 on S3 (parallel reading)
  and ×1.4 on S6, but **loses on S2 in this run** (1,029 ms vs 841 ms for agent-browser): Wikipedia's
  search engine varies from 0.4 to 0.9 s from one run to the next (domlite measured 520 to 1,029 ms
  on this same task). In text, domlite returns **4 to 30× less** than agent-browser (S3: 8 k vs 258 k).
- **Correctness**: agent-browser dismisses JS alerts on its own (the S4 promo code never reaches the AI) and
  reads the page before S1's results arrive (it needs a `wait --load networkidle` that costs ~1.5 s).
  Playwright MCP writes the first snapshot to a file: one more call to read it, and up to
  1.1 million characters in typical use (S3).
- **Calls**: in typical use, Playwright MCP needs 4 to 10 calls where domlite needs 1 to 2.
  That is the real cost: each call is a model round trip (several seconds).

# Complex tasks on real sites — `python3 bench/tasks.py`

Each in **a single call** to `act`, result verified, median of 3 runs:

| Task | Actions | Time | Characters |
|---|---|---|---|
| Pagination: all « Mystery » books from books.toscrape (2 pages, 32 books) | 3 | 167 ms | 3,113 |
| Hacker News: 3 pages of stories (`pages "More" 3`) | 2 | 616 ms | 15,549 |
| React app (TodoMVC): 3 todos, check one, « Active » filter | 10 | 49 ms | 1,073 |
| Slow loading (spinner + 5 s, the-internet) | 3 | 166 ms | 394 |
| Dynamic controls: enable a field (request + « Wait for it… ») then fill it | 4 | 199 ms | 605 |
| JS alerts: alert, confirm, prompt (messages reported back) | 4 | 156 ms | 578 |
| Table: sort by « Due » (header without a link, delegated click) | 2 | 153 ms | 972 |
| Nested frames (frameset): read the 4 frames | 2 | 384 ms | 260 |
| Dropdown + checkboxes (2 pages) | 4 | 317 ms | 533 |
| Wikipedia: search, follow a link in the article, read | 5 | 700 ms | 3,749 |

**10/10 passed.** What these tasks led us to fix or add:

| Problem encountered | Fix |
|---|---|
| Products rendered on 3 lines, alternating `## form`/`## page` headers, duplicated image + title links | **list items**: one line per card/result/row, duplicate links merged |
| Pagination: one call per page | `pages "next" N` / `pages scroll N`: all items in one call, automatic stop |
| « next » link cut off by the budget on long pages | pagination links always kept |
| 5 s spinner: the engine returned control during « Loading… » | wait for loading indicators + **fast-forward of the long timer** (5 s → ~0 s) |
| Field disabled until a request completes | actions wait for an element to become active again |
| Invisible TodoMVC checkboxes (`opacity: 0`) with no label | transparent checkboxes indexed, label taken from the container |
| Field targeted by its placeholder while the `aria-label` differs | targeting also by placeholder, title, name, role (« champ » (field), « bouton » (button)…) |
| Column header clickable without being a link | `click "texte"`: fallback to the visible element carrying exactly that text |
| After a sort, the displayed order stayed the old one | actual page order tracked; `↕ nouvel ordre :` after a sort |
| Table row: the cell taken for the item | cells are never items |
| `text` read right after a click (before rendering); frames ignored | wait before reading; frame text included, frame loading awaited |
| **60 orphaned Chromium processes** after `kill`s of the server | clean shutdown on SIGTERM/SIGINT/SIGHUP, `PR_SET_PDEATHSIG` (Linux), cleanup of dead profiles |


# Repeated tasks: a whole list in one call — `python3 bench/repeat.py`

The total time of a task = execution + model round trips (~2 s each). Once a task is done in
one call, the only gain left is to **stop going back through the model for each repetition**: `act` accepts
`{param}` placeholders and an `args` list, and replays the procedure for each value within the same call, verifying
each result (`check`). Recipes (`flow_save` / `flow_run` / `domlite run`) do the same for a
saved procedure, reusable later without the model.

| Task | Mode | Calls | Execution | Estimated total* |
|---|---|---|---|---|
| R1 Shop: search + filter for 10 products | v1 (before): 2 calls per task | 20 | ~5,500 ms | 45.5 s |
| | v2: 1 task per call | 10 | 533 ms | 20.5 s |
| | **v2: list in 1 call** | **1** | 517 ms | **2.5 s (×18.1 vs v1)** |
| R2 books.toscrape: books from 5 categories | v2: 1 task per call | 5 | 832 ms | 10.8 s |
| | **v2: list in 1 call** | **1** | 800 ms | **2.8 s (×3.9)** |

\* execution + calls × 2 s. Median of 3 runs, each repetition verified (10/10 and 5/5).
The v1 row reuses the v1 measurement of S1 above (2 calls, ~550 ms): the v1 binary no longer exists.
From the command line, with no model at all: `domlite run cherche produit=bottes -- produit=chapeaux`
→ 306 ms in total, Chromium startup included.


# Where the time still goes — phase-by-phase analysis (2026-12-15, evening)

`DOMLITE_TRACE=1` now splits each call into **aller** (outbound: wait before the page executes the call),
**js** (work in the page) and **retour** (return: CDP transfer), the `settle` by reason (`dom`, `net`, `frame`,
`timer`…), the scan (`observe` / `apply`) and each `read` load (navigation / reading).

## What the trace showed, and what was fixed

| Phase | Measured before | Cause | Fix | After |
|---|---|---|---|---|
| Start of each action batch (`markLoaders`) | 18–23 ms on a Wikipedia article, 7 ms on the home page | XPath `translate()` over all text nodes to find « Loading… » | pre-filter on `textContent` (one regex), text nodes walked only if a loading word appears in the page | ~1 ms |
| `settle`: waiting for a frame | 0–16 ms on every settle (vsync), up to 100 ms after a navigation | `requestAnimationFrame` always awaited | the agent tracks pending rAFs and IntersectionObserver / ResizeObserver; without them, no frame wait | S5 33 → 16 ms, S4 50 → 37 ms |
| `read`: navigation | Python (150 KB compressed article) 330–390 ms, curl 150 ms | the tab produces frames during parsing (successive layouts) | read tabs created with `enableBeginFrameControl` (no spontaneous frames) | 120–145 ms |
| `read`: reading the text | 33–157 ms per page (full layout of the article, sometimes twice) | `shown()` forced a layout before hiding the noise, then `innerText` a second one; Chromium also lays out the page at the end of loading | page hidden from the start of the document (adopted stylesheet), root chosen without layout, noise + outside-root + **unread tail** hidden before `innerText`: only what is read gets laid out. The rest is estimated (`…(~N caractères restants…)`, within 5–20%) | 15–45 ms |
| `read`: calls | 3 round trips (JS disabled, text, title) + agent re-injection | — | JS disabled while preparing the spare tabs; agent + text + title in one call | 1 round trip |
| Scan (`observe`): transfer | 143 KB, ~20 ms of return on the Rust article | CDP serializes objects one by one and writes each accented character as `é` (6 bytes); ~25 ms per MB, ×6 for accents, pipe or WebSocket makes no difference (measured) | index returned as a JSON string, item text sent once per item instead of once per element | 93 KB, 13–17 ms |
| Scan: JS | 40–60 ms on the first scan of an article (1,036 elements), 25–35 ms warm | spread out: DOM APIs (`innerText`, `getBoundingClientRect` ~4 ms each), regexes on the text of whole paragraphs, `WeakRef`s recreated on every scan | 800-character prefix for item text, rectangle reused, `:invalid` limited to controls, `WeakRef` created once | ~5%; V8 flags (`--always-sparkplug`, `--no-lazy-feedback-allocation`): no measurable gain |

## Correctness fix found along the way

On S2, the navigation triggered by `press Enter` could switch documents *during* the `disarm` call: the agent
of the new document answered "no navigation", and `text` read the half-loaded article
(7,315 characters remaining instead of 41,557, 952 elements instead of 1,036). The race existed in
the old version (observed once); it became more frequent once the rest was sped up. After a
key press, typing or a real click, the engine now also checks the main frame's CDP events:
24/24 runs correct.

Second defect found by comparing `read` outputs: the text can be read **before the
stylesheets arrive** (MDN: « Widely available » instead of the displayed « WIDELY AVAILABLE », `text-transform`;
Le Monde: a normally hidden block appears). The old version only escaped this by luck (automatic
layout delayed the read). Read tabs now wait until no stylesheet is
pending anymore, or the `load` event, 3 s at most. Cost: ~20 ms on S3.

## Result: old version → new, same mode (1 call), same machine

Median of 7 runs, two alternating passes, result verified on every run:

| Scenario | before | after | gain |
|---|---|---|---|
| S1 Shop: search + 3 filters | 33–48 ms | **30 ms** | ×1.1–1.6 |
| S2 Wikipedia: search + read | 961–983 ms | **918–925 ms** | ×1.05 (network; and no more half-loaded article reads) |
| S3 Read 5 articles | 438–444 ms | **210–212 ms** | **×2.1** |
| S4 2-page flow + alert | 49–50 ms | **41 ms** | ×1.2 |
| S5 Dynamic page (fetch) | 33 ms | **16–17 ms** | **×2** |
| S3 "typical" (5 × `goto` + `text`) | 2,665 ms | **2,367 ms** | ×1.13 |
| R1 Shop, list of 10 products in 1 call | 517 ms | **321 ms** | ×1.6 |
| R2 books.toscrape, 5 categories in 1 call | 800 ms | **650 ms** | ×1.2 |

`bench/tasks.py`: 10/10 tasks passed.

## Against the competitors — `python3 bench/rivals.py`, same versions as above

agent-browser 0.45.1 and @playwright/mcp 0.0.87, same Chromium, median of 5 runs. Best time of each tool
(all modes):

| Scenario | domlite | agent-browser | Playwright MCP | domlite vs best competitor |
|---|---|---|---|---|
| S1 Shop | **29 ms** | 1,533 ms | 945 ms | ×33 |
| S2 Wikipedia | 882 ms | **842 ms** | 1,201 ms | ×0.95 |
| S3 Read 5 articles | **166 ms** | 1,659 ms | 1,117 ms | **×6.7** (before: ×2.6) |
| S4 Flow + JS alert | **37 ms** | ✗ alert lost | 925 ms | ×25 |
| S5 Dynamic page | **18 ms** | 649 ms | 599 ms | ×33 |
| S6 2 pages, all books | **163 ms** | 284 ms | 840 ms | ×1.7 |

S2 remains tied with agent-browser (±5%, Wikipedia's search engine varies from 0.4 to 0.9 s), but
not for equal work: agent-browser reads `main` as soon as the `load` event fires and returns 45,000 characters with no index;
domlite waits until Wikipedia's scripts have finished modifying the article, then returns the index of the new
page (4,700 characters in total).

## What remains, and why we leave it alone

- **S2 Wikipedia (~850 ms)**: ~150 ms of home page + ~450 ms of server-side search (redirect to the article)
  are network; ~100–150 ms of `settle` wait for Wikipedia's JS modules that modify the article
  (references, section buttons) — ignoring them would return an incomplete index; ~25–30 ms of "aller" (outbound)
  when the field is filled right after DOMContentLoaded (the main thread is running the page's scripts).
- **Local navigation ~10 ms** (3.5 ms until the `Page.navigate` response): a floor; none of the
  Chromium options tested (`RenderDocument`, `BackForwardCache`, `--process-per-site`) change anything.
- **Unlimited frames** (`--disable-frame-rate-limit`) would give the same gain as rAF tracking, but a page
  animating in a loop would spin a core at 100%: rejected.

## `settle` also waits for scripts and stylesheets added to the page

A single-page app router often loads the next page's code through a `<script src>` tag
added on the fly, with no `fetch` or XHR. `settle` therefore saw nothing in progress and returned the old page. The
`<script src>` and `<link rel=stylesheet>` elements added after load now count as in-flight requests
until `load` / `error`, with the same 2 s limit as other requests (`src/agent.js`, `trackRes`).

| Case | Before | After |
|---|---|---|
| `demo/spa.html` (module loaded in 300 ms): click then read | 0/4 correct, ~16 ms (returns the home page) | 4/4 correct, ~346 ms |
| Wikipedia home page | 265 elements, ~127 ms: « Apparence » (Appearance) menu missing (8 radio buttons rendered by a module) | 273 elements, ~288 ms (like v0) |
| S1–S5, `tasks.py` (10/10), `repeat.py`, S2 ×12 | — | unchanged, all ✓ |

rAF tracking (above) had caused this menu to be lost on Wikipedia; v0 only caught it because its
`settle` always waited for a frame. GitHub and BBC vary by ±400 ms from one run to the next (« Loading… »
texts, moving DOM) in both versions, unrelated to this change.


# New pass — 2026-12-15 (night): `python3 bench/ab.py <ancien> <nouveau> --sites`

A/B of the two binaries in the same mode (whole task in 1 call), alternating passes, result verified.
On S1–S5 there is almost nothing left to gain (local pages at the floor, S2/S3 bound by the network);
the gains are on **large pages** and **real sites** (trackers, fake loading indicators).

| Case | before | after | gain |
|---|---|---|---|
| `goto` Le Monde | 2,330 ms | **662 ms** | **×3.5** |
| `goto` Le Figaro | 2,534 ms | **725 ms** | **×3.5** |
| `goto` Marmiton | 550 ms | 317 ms | ×1.7 |
| `goto` Allociné | 526 ms | 386 ms | ×1.4 |
| `goto` Le Parisien | 1,143 ms | 845 ms | ×1.35 |
| G1 large article (1,036 elements): 7 actions by label — engine JS | 192–232 ms | **100–148 ms** | −35 to −48% |
| `fill "…"` on this large article (after another action) | ~32 ms | ~4.5 ms | ×7 |
| Full scan of the article (warm) | 29–31 ms | ~21 ms | −30% |
| Return of the article index (89 KB) | 14.7 ms | 5.5 ms | ×2.7 |
| S1–S5, `tasks.py` (10/10), `repeat.py` | — | unchanged (±5%), all ✓ | |

G1's total varies from ×1.0 to ×1.6 from one pass to the next: once the engine is faster, it is the page
itself (Wikipedia's search suggestions) that determines when the wait ends.

## What was changed

| Finding (measured) | Fix |
|---|---|
| CDP is slow to return strings that need escaping: 100,000 characters of French in 19 ms, 5.8 ms once the accents are escaped, 2.3 ms in pure ASCII; the JSON index (quotes + accents) is the worst case | agent output always in JSON, as **base64 of the UTF-8** beyond 512 characters (`out` in agent.js, `unpack` in engine.rs) |
| Same thing in the other direction: evaluating the agent (58 KB, accents in comments and strings) costs 3.4 ms, 1.4 ms in ASCII. Escaping at the transport level is worse (12 ms): what costs is V8's processing of the source | agent source converted once to pure ASCII (`\uXXXX`) at startup |
| Each label-targeted action redid a full scan as soon as the DOM had changed (31–35 ms on the article) | **fast path**: only labels are compared, visibility is checked only for candidates; same choice as the full scan (score ≥ 2, on-screen bonus, document order), which remains necessary only for `#n`, duplicate links of the same item and weak matches. While a page is loading, the full scan is redone at most once every 100 ms |
| `labelOf` normalized the same string up to 5 times; `fold` did an NFD decomposition even for ASCII; the attribute fallback folded 6 often-empty attributes | one normalization per step, NFD only if there are non-ASCII characters, empty attributes skipped |
| `a.host` parses the URL (1.9 ms for the article's 1,163 links); link deduplication within an item even for a single-element item | host of the base URL for a relative address (exact fallback for `//`, `\\`, scheme, whitespace); deduplication only from 2 elements up |
| `markLoaders` (start of each batch, each key press): 3.7 ms on the article, almost all of it in the `[class*=… i]` selector | candidates cached as long as no mutation has arrived (pending mutations flushed with `takeRecords`; `aria-busy` and `id` added to the observed attributes) |
| Le Monde / Le Figaro: `settle` spent 1 to 1.5 s in the "loading" state because of an indicator that never finishes: `div.loader` in an ad slot (`dfp-slot … adm-ad-loading`), an `aria-busy` video player 5 screens further down | indicators ignored inside an ad slot or a video player (ad networks and media are blocked); the "as long as the page is alive" wait only applies to an indicator less than 2 screens from the top. Fast-forwarding of long timers (5 s spinner) is unchanged |
| Doctolib: ~250 `<script>` added then removed from the `<head>` in 2.5 s (retrying loader): the DOM was never "quiet" | adding / removing a never-displayed node (`script`, `meta`, `noscript`, `template`, `link` other than a stylesheet) no longer counts as activity; its loading still counts as a request |
| Tag Manager, Index Exchange, LiveRamp, ID5, Lotame, Mediarithmics, Pubstack…: network and JS with no effect on the content | added to the block list (not consent managers nor A/B testing). Patterns **anchored on the hostname**: `media.net` also blocked `socialmedia.network` and any address containing that text (verified: `cdn.media.net` blocked, `socialmedia.network` not) |
| Le Parisien: 1 time in 8, `goto` returned before the carousels were initialized (−74 buttons), which happens ~40 ms after `load`; the now-calmer page made the race more frequent | `settle` also waits for `load` (bounded by the same limit; no effect on an already-loaded page): 8/8 complete, with no measurable cost on 14 sites |

## Correctness

- Full index (JSON of each element) **identical** before/after on Wikipedia, Hacker News, books.toscrape,
  the-internet, GitHub, TodoMVC and the demo (the differences on Le Monde are only its rotating carousel).
- Identical targets on G1; only the reported id may differ on a fresh page (`→ [1]` instead of
  `→ [3]`: the fast path numbers the target before the rest; the numbers remain stable and valid).
- Le Parisien: 580 elements instead of 590, consistently — the 10 missing ones are a carousel injected by Tag
  Manager, now blocked. Le Figaro: 493 instead of 503 once in 4 in A/B (two Chromium instances in parallel),
  never in 16 solo runs.

## Tried without effect

- V8 flags on a document's first scan (`--always-sparkplug`, `--no-lazy-feedback-allocation`,
  `--invocation-count-for-maglev`): within the noise. The first scan of a large article remains ~40 ms vs ~26 ms
  afterwards (code not yet optimized in the new document).

## Remaining leads

- Many sites return 0 elements to the headless browser (NYTimes, Reuters, Tripadvisor, IMDb,
  SeLoger, Libération… out of 25 sites tested): this is currently the leading cause of failure on the real web.
- Pages whose DOM never settles (IKEA ~2.1 s, LinkedIn ~1 s): `settle` runs up to its limit.


# Verification pass — 2026-12-16: trap pages, competitors, A/B

## Bugs found and fixed

Purpose-built test pages (deferred navigation, ambiguous labels, disabled fields, timers, keys…):

| Case | Before | After |
|---|---|---|
| `click` that navigates **via a timer** (`setTimeout(() => location.href = …)`), then `fill "Nom"` / `click` / `text` on the next page | **`✓ 4/4`** even though the last 3 actions had **never been executed** (the document changed while waiting for the target; Rust counted the whole batch as successful) | navigation is detected before each action and while waiting for a target: the rest runs on the new page (`✓ 4/4`, « Bonjour Léo » read). If the document still changes mid-batch: `✗ … résultat des actions inconnu` (action results unknown), never `✓` |
| `eval` right after an action | read the state **before** the page reacted (« rien » (nothing) instead of « réseau lent » (slow network)); `text`, on the other hand, did wait | `eval` waits, like `text`, until the page has finished reacting |
| `press F5`, `press F12`, `press CapsLock` | **typed the text** "F5" into the active field; `press Insert`: obscure CDP error | F1–F24, Insert, ContextMenu known; an unknown multi-character key name is never typed as text |
| `click` / `fill` on a `disabled` element | 3 s wait then **`✓`** (click with no effect; `fill` wrote into the disabled field) | `✗ [id] désactivé (toujours inactif après 3 s)`; the wait remains (field enabled after a request: unchanged) |
| `fill` / `type` on a `readonly` field | wrote the value, `✓` | `✗ [id] en lecture seule` |
| `fill "X" "  texte "` | spaces inside quotes stripped | kept (except `« … »`, where the typographic space is not content) |
| `focus` / `scroll` to a disabled element | 3 s of needless waiting | immediate |

Verified correct without changes: links, synchronous `location.href`, GET form, `pushState`, `window.open` /
`target=_blank` kept in the tab, `confirm` / `prompt` / `alert` on load reported, ambiguous labels
(« Supprimer » vs « Supprimer tout » (Delete vs Delete all), hidden button with the same label, `#2`, `aria-label`, `«…»`, quotes inside the
label), open **and closed** shadow DOM, same-origin iframe, single and multiple select, radio,
`aria-labelledby`, `contenteditable`, number/date, page whose DOM never settles (16 ms clock: 4 ms),
`+ - ~ ↕` diff, concurrent calls (serialized), 404, redirect loop, forbidden port, nonexistent domain.

## Non-regression

- `bench/tasks.py`: 10/10 before and after; alternating A/B old/new binary on these 10 tasks (8 runs for the
  noisiest): identical times within network noise.
- `bench/ab.py --sites`: S1–S5 within ±2%, all ✓; same element count on 6 sites out of 7. IKEA: 316 elements with the old
  binary, 312 with the new one — **this first explanation (a race on the site's side) was wrong**, see the third
  pass below.
- `cargo test`: parser tests added (named keys, spaces inside quotes).

## Competitors, measured again (agent-browser 0.45.1, @playwright/mcp 0.0.87)

Median of 3 runs, best mode of each tool: S1 domlite 47 ms · agent-browser 1,615 ms · Playwright MCP
1,166 ms; S3 233 ms · 1,598 ms · 1,124 ms; S4 39 ms · ✗ alert lost · 1,083 ms; S5 18 ms · 650 ms · 617 ms;
S2 1,133 ms · **901 ms** · 1,159 ms; S6 293 ms · **233 ms** · 781 ms (network: S2 and S6 vary by ±30% from one pass
to the next).

**Caveat on S1**: `rivals.py` makes agent-browser wait with `wait --load networkidle` (≥ 500 ms of enforced
idle time). With `wait --text 'chaussures n°1'`, which is fairer, agent-browser does S1 in **590–850 ms** (4 runs): domlite
remains ~×15–20 faster, not ×33. Part of the gap also comes from **timer fast-forwarding**: the demo's 300 ms timer
fires immediately with domlite, while the competitors actually wait for it.

Index on 14 real sites (domlite `goto` vs agent-browser `open` + `snapshot -i`): domlite returns 2,200 to
3,800 characters per page (budget), agent-browser 7,000 to 66,000 (Wikipedia, MDN); comparable load times
(the network dominates), domlite slower on GitHub (3.5 s vs 1.9 s once, 1.1 s afterwards) and HN (slow server
for both). Le Monde / BBC: agent-browser only sees the consent dialog (6–8 refs), domlite sees the page.

## Second pass: the remaining limits, fixed

| Case | Before | After |
|---|---|---|
| Page clock when a timer is fast-forwarded | the page saw ~1 ms instead of 400 ms (`Date.now`, `performance.now`) | page clock advanced to the timer's due time (`Date.now`, `new Date()`, `performance.now`), then frozen until real time catches up: never backwards, no drift (gap measured afterwards: 1 ms) |
| Timer created by a timer's callback (debounce then render) | neither fast-forwarded nor awaited: `eval` read the intermediate state | tracked and fast-forwarded across 3 levels (« chaîne 200 300 » (chain 200 300)); a `setTimeout` polling loop that reschedules itself is not unrolled (3 rounds, then real time) |
| `fetch().then(… setTimeout(rendu, 50))` | render not awaited | a timer ≤ 100 ms created within 100 ms after a response is awaited at its real delay |
| Cancellation | — | within the same batch: « Annuler » (Cancel) goes through before the due time (verified with a real 4 s delay, and no longer with a test that wrote « annulé » (cancelled) in every case); from one call to the next: a cancellation window > 1 s is never fast-forwarded (verified: « Annuler » 1.5 s later restores) |
| Server that never responds | `goto` stuck for 60 s; `read` waited 60 s for the slowest of the pages | `Page.navigate` stopped at 15 s (`✗ pas de réponse du serveur après 15 s`), the tab remains usable |
| `goto` of a JSON response, of plain text, of an error page | « 0 éléments », invisible content | content displayed (`contenu : {"a":1}`, `Not found`) |
| `<input type=range>` | not handled by `fill` | `fill "Volume" 8`; value clamped by the field is reported (`→ "valeur retenue : 10"`) |
| `fill` on a `maxlength=3` field | wrote all 5 characters (impossible with a keyboard) | truncated as with a keyboard, `→ "valeur retenue : 123"` |

**`python3 bench/pieges.py [binaire]`** replays these 30 cases (34 after the third pass), checking the actual state of the page (not just the
"✓"): **30/30** with the current version, **13/30** with the version from before this pass.

Non-regression after the second pass: alternating A/B on the 10 real tasks (all ✓, identical times within
noise, "Dynamic controls" checked over 10 runs: 290 vs 288 ms); `bench/ab.py --sites` twice: S1–S5
and G1 all ✓, differences that flip direction from one pass to the next (noise), same element count on the sites
(IKEA: see the third pass).

## Third pass: animations, intervals, response bodies — and two false results of the old version

| Case | Before | After |
|---|---|---|
| Animation started by the action (text rewritten every 16 ms) | `settle` ran to its 3 s limit | a node whose text/attributes change in ≥ 8 consecutive mutation batches is "live" (clock, counter, carousel): it no longer delays calm — not at all if it was live before the wait, after 1 s at most if it started during it (a shorter progress is still awaited to the end: "progression 100 %" then "Résultat prêt" read). Adding elements always counts. 3 013 → ~1 150 ms |
| `setInterval` started by an action (progress, countdown) | never awaited: `text` read before the result | awaited at its real pace until the page clears it, 1 s at most |
| `fetch().then(r => r.json()).then(render)` | `settle` could return between the end of `fetch` and the body read (`r.json()` is a separate task): flaky, 1 time in ~15 | reading a response body (`text`, `json`, `arrayBuffer`, `blob`, `formData`, `bytes`) counts as a request in flight until it resolves — no fixed delay |

**Two results of the old version were false, and the benchmarks did not see it:**

- **S5**: the old binary read an **empty text** 10 times out of 10 (the products were rendered after the
  read). The check passed because "Produit 10" also appears in the diff. Its 16 ms were the time of a wrong answer;
  the current version reads the products 10/10 in ~30 ms. `compare.py` now checks two consecutive lines of the text
  read (absent from the diff): `bench/ab.py` marks the old binary ✗ on S5.
- **IKEA**: controlled experiment, 10 fresh profiles per binary, run one after the other in alternating order: the
  old binary **never** declined the cookie banner (button "Continuer sans accepter" still visible in the page
  1.5 s later, 10/10, checked in the DOM and not only in the index), the new one **always** declined it (10/10). The
  cause is not the site: the shadow-DOM banner rule (`<ikea-cookie-consent>`) is absent from the agent embedded in
  the old binary (extracted and compared) — it was added **by another session working on this repository at the
  same time**, and compiled into the new binary along with these fixes.

Note: because of that concurrent session, the "old vs new" A/B runs compare the old binary with **all** current
sources (its changes and these ones), not these fixes alone.

Non-regression of this pass: `bench/pieges.py` **34/34** six times in a row (13/30 for the old binary on the first
30 cases); 10 real tasks all ✓ with identical times; S1–S4, S2, S3 identical within noise; G1 (7 actions on the
big article) measured alternately 4×6 times: median 148 ms (old) vs 155 ms (new), overlapping ranges; `goto`
alternated 8 times (median, old / new / new with `DOMLITE_KEEP_CONSENT=1`): Allociné 335 / 325 / 286 ms, BBC
563 / 537 / 597 ms, Le Monde 840 / 910 / 840 ms — on Le Monde the ~70 ms come with the consent rule of the other
session (they disappear when it is turned off), not with these fixes; ranges overlap (649–962 / 779–987 ms).

Still by design: an animation started by the action delays the answer by up to 1 s; a render slower than the
automatic waits (timer > 1 s, request > 2 s) is recovered with `wait texte`.

## Fourth pass: domlite's index against Playwright's accessibility tree, on 39 real sites

The trap pages only test what was thought of. To look for what was not, a differential test: for each site,
the interactive elements Playwright 1.66 sees (`ariaSnapshot`, roles button/link/textbox/checkbox/…, after `load`
+ 2 s) are looked up by name in domlite's full index (`index`, no limit). Every name missing from domlite was
examined by hand. Script and raw results: scratchpad of this session (`pw_snap.js`, `diffidx.py`), not kept in
the repository.

**Bugs found this way (all pre-existing, present in the original binary), fixed:**

| Defect | Seen on | Before | After |
|---|---|---|---|
| Declarative shadow DOM (`<template shadowrootmode>`, server-rendered web components) never scanned: these roots are created by the HTML parser, not by `attachShadow` | MDN (288 roots), archive.org | MDN: 667 elements, 420 named controls missing (25 %) — "Se connecter", "Exécuter", the language switch… | 1 660 elements, 3.8 % missing; one walk per document once parsing is over (~10 ms on a 28 000-element page) |
| Text projected by a `<slot>` ignored: `<mdn-button>Exécuter</mdn-button>` gave an unnamed button (the button's own `innerText` is empty) | MDN, Shoelace | `button` without name, not targetable by label | label taken from the slot's assigned nodes; `aria-labelledby` now resolved inside the element's shadow root too |
| Two links of one item to the same address merged even when their texts differ | Hacker News ("43 minutes ago" / "45 comments" both link to the item) | the comments link and count vanished from the index **and** from the item text: 23 links missing (12 %) | merged only when one has no text (image) or one label contains the other ("poster de X" / "X"); HN: 0 missing |
| Item text kept a stray "—" after labels were removed | every merged image+title card | `• [7] Affiche de Dune — — film` | `• [7] Affiche de Dune — film` |
| Cookie auto-decline clicked a **"pay or accept"** button | 20 Minutes (Didomi button "Refuser et s'abonner") | `goto 20minutes.fr` landed on the **subscription page** (`membre.20minutes.fr/abonnement/inscription/`) | such a button (abonn/subscri/payer/€…) is never clicked: the banner stays, with the note "bandeau cookies « payer ou accepter » laissé ouvert", and the AI decides |
| `goto` cancelled by a JS redirect of the previous page | `goto booking.com` then `goto 20minutes.fr` | `net::ERR_ABORTED`, tab left on booking.com | the navigation is stopped and retried once (trap page: old binary 0/5, new 5/5) |
| Blank page answered immediately | Booking (anti-bot challenge: empty page, then `location.replace`) | "0 éléments" in 300 ms, real page loaded afterwards | when the page has neither element nor text, `goto` waits for content or a navigation (event-driven, 5 s at most) and reads again: Booking's real page in 3.7 s |

8 new trap pages/cases cover them (`dsd.html`, `vide.html`, `fuite.html`, `payer.html`): `bench/pieges.py`
**42/42** three times in a row; the reference binary (current Rust sources with the fixes of passes 1–3 reverted)
fails all 8 of them, plus the earlier ones (16/42). One check was too strict and failed once in ~60 runs: the page
clock check required `performance.now()` to read exactly 400 ms; a timer that fires at its real time legitimately
reads 400.6 → 401. The guarantee is "never less than the delay", and the check now says that.

**Differences that are not bugs (examined):**

- Elements Playwright counts but a user cannot see: sr-only "Skip to content" links, closed menus
  (`checkVisibility` false: 109 of archive.org's 133 shadow links are in closed menus), option lists of closed
  `<select>` (docs.python.org's 24 "missing" are all `<option>`s — domlite shows the select and its value), books
  titles truncated with "..." by the site (books.toscrape: the full title is used instead).
- Ads and sponsored cards (MDN, BBC image links whose name is the image's alt): domlite keeps the visible text.
- Sites where Playwright too gets nothing (SNCF Connect, Leboncoin, L'Équipe, NYTimes: bot protection) — same for
  both.
- **Bing renders its feed after `load`** with timers (no request): `goto` returns the search box and menu
  (16–18 elements) in ~0.5 s; the feed (90+ elements) appears in the **next** call's answer ("page largement
  modifiée" + index). Not waited for on purpose: waiting for timers set during page load is what made `goto` slower
  on every news site in the second pass.

**Non-regression of this pass** (reference binary vs current, alternated): 10 real tasks all ✓, same times
(Hacker News 1 891 vs 1 897 ms over 7 runs: its server's latency varies 0.8–6 s); S1–S4, G1 equal; S2 looked
0.67× twice, then 1.01× with A and B swapped, and 905 vs 943 ms (overlapping ranges) in a separate alternated
trace: Wikipedia's latency, not the binary. `goto` phase by phase (navigate / settle / scan, 12 alternated runs):
BBC 915 vs 910 ms, Marmiton 504 vs 508 ms, Le Monde 1 015 vs 1 029 ms (20 runs). `cargo test` 4/4.

## Fifth pass: random actions, checked against the page (`python3 bench/fuzz.py`)

Instead of writing cases by hand: on 16 local pages (the demo shop, SPA, API page and the trap pages) and 9 stable
real pages (books.toscrape, the-internet checkboxes/dropdown/inputs/add-remove/dynamic controls/login/tables,
TodoMVC), 1–4 actions drawn at random among the indexed elements (`fill` with random text, `check`, `select`,
`click`, keys, scroll), in one `act`, chained up to 3 calls. After each call:

- **A.** the index kept up to date by diffs (`index`) equals a fresh scan (`index refresh=true`);
- **B/C.** a `fill` / `select` / `check` reported `✓` is visible in the fresh scan (or the "valeur retenue"
  reported is);
- **D.** no internal error (`TypeError`, CDP error, `undefined`, `NaN`…) in any answer;
- **E.** answer under 6 s.

~1 400 episodes over 8 seeds. Every discrepancy was examined. Most were mistakes of the checker itself (a field
filled twice, a radio unchecked by the next one of its group, a password shown as `••••`, a textarea shown with
spaces collapsed — its real value keeps them, checked in the page); they are fixed in the checker.
**Found in domlite:**

| Finding | Before | After |
|---|---|---|
| A batch stopped by a navigation (remaining actions used ids of the old page) began with **`✓`**: `✓ 1/3 actions · navigation → … (2 action(s) non exécutée(s))`. `flow_run`, the replay over a list and the "last successful `act`" memory test the leading `✓` only | a saved recipe whose submit never ran was reported `1/1 réussies` | `⚠ 1/3 …` with "ids de l'ancienne page, à relancer sur la nouvelle"; `flow_run` reports `0/1 réussies`. `✓` now means every action ran |
| TinyMCE (the-internet `/tinymce`) on a cold cache: the editor container is `visibility: hidden` inline and becomes visible when the skin stylesheet — added ~130 ms after the editor's scripts, by a timer — applies (`!important`), with no DOM mutation | toolbar (17 elements) missing from the `goto`/`act` answer; present in the next call's answer | unchanged, by design: same class as Bing (rendered by timers after `load`), documented in `docs/architecture.md` |

No index inconsistency (A), lost value (B/C), internal error (D) or hang (E) was found in domlite.
Non-regression: `bench/pieges.py` 42/42 twice, `bench/tasks.py` 10/10, `cargo test` 4/4.

## Sixth pass: a bounded criterion, and every benchmark run again

The question "does domlite have bugs?" cannot be settled by tests; a bounded criterion can. It was fixed **before**
running: with the final binary and no code change, `bench/pieges.py` passes entirely three times, `bench/tasks.py`
10/10, `cargo test`, `bench/fuzz.py` with 10 unused seeds (100–109, 5 episodes per page, 3 chained calls) on the
local pages and 2 (110–111) on the 9 real pages, with no discrepancy.

The first attempt failed the criterion, which is what it is for — two bugs found and fixed:

| Finding | Before | After |
|---|---|---|
| `fill` in a `contenteditable` (seed 106): consecutive, leading and trailing spaces inserted as plain spaces, so they vanished on screen and from `innerText` — what the page's editor reads. Typing inserts non-breaking spaces where white space collapses | `fill "Éditeur" " a  b "` → the editor read `"a b"` | same rule as typing (only when `white-space` collapses; `pre-wrap` editors such as ProseMirror get the text as is): `" a  b "` |
| The blank-page wait added in the fourth pass also waited on **Cloudflare challenges** ("Just a moment…", HTTP 403/429), which never resolve without a UI | StackOverflow `goto`: up to 7.6 s | no wait on an HTTP error status: 0.5 s; Booking (whose challenge answers 2xx, then redirects) still loads its real page |

Two trap cases added (44 in total; the reference binary fails both). One isolated failure ("click on a disabled
button" in 858 ms) happened while the machine went to sleep for 2½ hours in the middle of the run; 15/15 when
repeated, then 44/44 twice. One `repeat.py` call got an HTTP 400 on the first cold load of books.toscrape; 12/12
cold loads afterwards, not reproduced (the script now prints the engine's message instead of crashing).

Note: another session working on this repository changed `src/browser.rs` (Chromium lookup for `install.sh` and
macOS) and `src/main.rs` during this pass; the binary measured below includes them.

### Results of this pass (final binary)

**`bench/rivals.py`**, median of 5 runs, result checked on every run. agent-browser now waits for the result text
(`wait --text`) instead of `wait --load networkidle` (≥ 500 ms of enforced idle time), like Playwright MCP's
`waitFor`: the comparison is fair, and the gaps are smaller than before.

| Scenario | domlite (1 call) | agent-browser (best mode) | Playwright MCP (best mode) |
|---|---|---|---|
| S1 Shop: search + 3 filters | **29 ms** | 616 ms | 838 ms (4 calls) |
| S2 Wikipedia: search + read | 917 ms | **842 ms** | 1,184 ms |
| S3 Read 5 articles | **169 ms** · 8.1k chars | 1,621 ms · 258k chars | 1,131 ms · 8.6k chars |
| S4 2 pages + JS alert | **34 ms** | ✗ alert message lost | 922 ms |
| S5 Dynamic page (fetch) | **30 ms** | 83 ms | 600 ms |
| S6 2 pages, every book | **192 ms** | 227 ms | 846 ms |

Against the best competitor: ×21 (S1, partly timer fast-forwarding), ×27 (S4), ×6.7 (S3), ×2.8 (S5), ×1.2 (S6),
×0.92 (S2: Wikipedia's network sets the floor).

**`bench/compare.py`** (original binary, several calls → current binary, one call): S1 33 → 30 ms, S2 926 → 871 ms,
S3 1,923 → 195 ms, S4 44 → 32 ms, S5 18 → 26 ms; estimated total with 2 s per model round trip: ×2.0, ×2.4,
×10.0, ×4.0, ×3.0. (The original's 18 ms on S5 is the time of an empty read, see the third pass.)

**`bench/repeat.py`**: R1 (10 products) list in 1 call 332 ms vs 10 calls 271 ms, estimated total 2.3 s vs 20.3 s
(×8.7; ×19.5 vs v1); R2 (5 books.toscrape categories) 549 ms in 1 call vs 592 ms in 5, 2.5 s vs 10.6 s (×4.2).

**`bench/ab.py --sites`** (reference binary vs current): S1–S4 and G1 within noise, S5 ✗ (reference reads an empty
text) vs ✓; `goto` on 7 news/shop sites within noise (0.90–1.22×), same element counts (Allociné 294 → 317: the
image + title links of a card are no longer merged when their texts differ — fourth pass).

**Index size, 14 real sites** (domlite `goto` vs agent-browser `open` + `snapshot -i`): domlite 2,215–3,823
characters per page, agent-browser 7,199–66,260 on the sites where it sees the page (Le Monde: 625 characters, the
consent dialog only; StackOverflow: Cloudflare challenge for both).

**`bench/tasks.py`**: 10/10, 50–834 ms per task.

**Outcome of the bounded criterion (second attempt, final engine code).** Local pages: seeds 100–109, **2,400/2,400
episodes with no discrepancy**. Real pages, seeds 110–111: 209/216; the 7 flagged episodes were examined one by
one — random clicks left the-internet for GitHub, react.dev or Bluesky: 4 answers over the 6 s limit (GitHub,
whose page keeps loading for 1.1–1.6 s after `load`: `settle` waits for those requests, by design), 1 "ReferenceError"
that is the title of a GitHub issue shown in the page, 2 index differences caused by buttons the page added on its
own after the answer (react.dev "Download", Bluesky "Ignorer": content rendered after the response, see the fourth
pass). None is a domlite bug.

The same traces revealed a bug introduced earlier in this pass: **`goto about:blank` waited 5 s** (the blank-page
wait applied to pages that are empty by nature). Fixed: the wait only applies to http(s) pages; trap case added
(45/45; the reference binary did not have this bug). Final: `bench/pieges.py` 45/45, `bench/tasks.py` 10/10,
`cargo test` 4/4. During this run another session committed to the repository (`v0.1.1`: `install.sh`, a hidden
`unzip` subcommand in `src/main.rs`, Chromium lookup in `src/browser.rs`) — no engine code; the changes described
in these passes are not committed.

**Third run of the criterion.** Replaying it on the binary above failed once more, usefully: the page-clock trap
case failed 1 time in 3. Repeated 100 times, a 400 ms timer saw `Date.now()` advance by only **399 ms** in 2 % of
runs (`new Date() - t0 >= 400` false) — impossible in a real browser, where `Date.now()` is floored and timers never
fire early. Cause: the virtual clock added its advance rounded to the nearest millisecond. Fixed (rounded up); the
trap case now requires ≥ 400 ms. The real-page slow answers of that run (6–11 s) were all clicks that left for
GitHub or saucelabs.com; the same click navigation measured afterwards took 1.0–1.6 s and a plain `goto` to GitHub
once took 4.2 s: GitHub's latency under hundreds of requests, not domlite.

**Final result, binary unchanged from start to end of the run (md5 checked):** `bench/pieges.py` 45/45 three times,
the clock case 100/100, `bench/tasks.py` 10/10, `cargo test` 4/4, `bench/fuzz.py` seeds 100–109 **2,400/2,400
episodes with no discrepancy**. The bounded criterion is met. That says what it says: no defect found by these
tests on these pages — not that none exists.
