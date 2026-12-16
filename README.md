<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/domlite-mark-white.svg">
    <img src="assets/logo/domlite-mark.svg" alt="domlite logo" width="140">
  </picture>
</p>

<h1 align="center">domlite</h1>

<p align="center">
  <b>The browser for AI agents: a whole task in a single call.</b><br>
  Fast browser MCP server for Claude Code, Cursor, Codex and any MCP client · Rust · Chromium over CDP
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/built%20with-Rust-orange.svg" alt="Written in Rust">
  <img src="https://img.shields.io/badge/MCP-stdio%20server-8A2BE2.svg" alt="Model Context Protocol server">
</p>

**domlite is an open-source browser automation MCP server for AI agents, written in Rust.** It drives a headless
Chromium over the Chrome DevTools Protocol and lets an LLM agent (Claude Code, Claude Desktop, Cursor, VS Code,
Codex, Windsurf, Gemini CLI or any MCP client) browse, fill forms, click and read web pages in **one tool call per
task**. It is a fast alternative to Playwright MCP and agent-browser.

Instead of the full DOM or a screenshot, the agent gets a **compact index of the interactive elements, grouped by area**, then **only
what changed**. It targets elements **by their label**, chains actions and pages in **the same call**, and
domlite waits for **exactly** the end of the page's reaction, with no fixed delay.

<p align="center">
  <img src="assets/demo-wikipedia.gif" alt="An AI agent walks through Wikipedia (Rust → Mozilla → Firefox) in a single domlite call" width="900">
</p>

One call, five actions: search, pick a category, tick a box, apply the filters
(the demo shop page is in French, so the labels are too):

```text
goto localhost:8766 ; fill "Rechercher" chaussures ; select "Catégorie" Livres ; check "En stock" ; click "Appliquer les filtres"
```

What the agent gets back:

```text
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

Format: `[id] role "label"` then the state: `= "value"`, `[x]`, `{options}`, `(ouvert)` (open), `(actuel)`
(current), `*requis` (required), `(désactivé)` (disabled), `⚠ "error message"`, `↗external-domain`, `‹context›`
(for duplicate labels). Header: title, URL, element count, scroll position, `HTTP 404`, focused element, **open
modal**. `role=alert/status` messages and `alert()`: `! …` lines. Consecutive links are listed inline
(`liens : [9] Début · [10] Histoire`); on a big page the index is capped (~2,500 characters), keeping the
controls and what is on screen; the rest is found with `index filter="word"`.

## domlite vs Playwright MCP and agent-browser

Compared with [agent-browser](https://github.com/vercel-labs/agent-browser) (Vercel, 0.45.1) and
[Playwright MCP](https://github.com/microsoft/playwright-mcp) (Microsoft, 0.0.87): same machine, same
Chromium, median of 5 runs, **result checked on every run** (`python3 bench/rivals.py`, details in
[BENCHMARK.md](BENCHMARK.md)).

- **One task = one call.** Label targeting and automatic waiting for each element: a single `act` fills,
  ticks, clicks, changes page and reads the result. In typical use, Playwright MCP needs 4 to 10 calls where
  domlite needs 1 or 2. Each call is a model round trip of several seconds: that is the cost that dominates.
- **Exact waits instead of fixed delays.** Navigation detected through CDP, DOM quiet, fetch/XHR requests,
  timers created by the action (short ones fire right away), spinners and `aria-busy`. On local or dynamic
  pages, domlite is **19 to 27× faster** than the best competitor.
- **Far less text to read.** On 14 real sites, 2,200 to 3,800 characters per page versus 7,000 to 66,000 for
  agent-browser. Reading 5 articles: 8k characters versus 258k (agent-browser) and up to 1.1 million in
  typical use (Playwright MCP).
- **Nothing gets lost.** `alert/confirm/prompt` messages reach the agent (agent-browser dismisses them on its
  own: the message never arrives), shadow DOM **even closed**, same-origin iframes, styled checkboxes, lists
  rendered one line per item with their context (`‹chaussures n°1 — 10 €›`).
- **Cookie banners rejected automatically**, always with the most protective choice. On Le Monde or the BBC,
  agent-browser only sees the consent dialog; domlite sees the page.
- **Parallel and repeated work without going back to the model.** `read` reads several pages at once, `act`
  takes 2 to 8 parallel tasks or a list of values, and recipes (`flow_save` / `domlite run`) replay a
  procedure with no AI at all.
- **A single Rust binary**, no Node, with Chromium pre-warmed.

| Scenario (best mode of each tool) | domlite | agent-browser | Playwright MCP |
|---|---|---|---|
| Shop: search + 3 filters | **33 ms** · 1 call | 1,585 ms | 898 ms · 4 calls |
| 2-page flow + JS alert | **50 ms** | ✗ alert message lost | 937 ms |
| Dynamic page (fetch) | **31 ms** | 648 ms | 606 ms |
| Read 5 articles | **458 ms** · 8k chars | 1,657 ms · 258k chars | 1,206 ms · 8.6k chars |
| 2 pages, every book | **188 ms** | 266 ms | 857 ms |
| Wikipedia: search + read | 1,029 ms · 4.7k chars | **841 ms** · 45k chars | 1,177 ms · 2k chars |

To be fair: when the site's own network time dominates (Wikipedia, remote pagination), the three tools are
within ±30% of each other from one run to the next, and agent-browser sometimes wins. On the shop, part of the
gap comes from agent-browser's `wait --load networkidle`; with a finer wait it drops to 590–850 ms, and domlite
stays 15 to 20× faster.

## Getting started

```bash
git clone https://github.com/leopoldcst/domlite && cd domlite
```

```bash
cargo build --release
```

```bash
claude mcp add domlite -- "$PWD/target/release/domlite" mcp
```

Or with Docker (Chromium included, nothing else to install):

```bash
docker build -t domlite https://github.com/leopoldcst/domlite.git
```

```bash
claude mcp add domlite -- docker run -i --rm domlite
```

### Other MCP clients (Claude Desktop, Cursor, VS Code, Codex, Windsurf…)

domlite is a standard MCP server over stdio: `domlite mcp`. Most clients take the same JSON block:

```json
{
  "mcpServers": {
    "domlite": { "command": "/path/to/domlite/target/release/domlite", "args": ["mcp"] }
  }
}
```

| Client | Where to put it |
|---|---|
| Claude Desktop | `claude_desktop_config.json` (Settings → Developer → Edit config) |
| Cursor | `~/.cursor/mcp.json` or `.cursor/mcp.json` in the project |
| Windsurf | `~/.codeium/windsurf/mcp_config.json` |
| Gemini CLI | `~/.gemini/settings.json` |
| VS Code (Copilot) | `.vscode/mcp.json`, with `"servers"` instead of `"mcpServers"` and `"type": "stdio"` |
| Codex CLI | `codex mcp add domlite -- /path/to/domlite/target/release/domlite mcp` |

With Docker, use `"command": "docker", "args": ["run", "-i", "--rm", "domlite"]`.

Chromium is looked up in `--chrome`, `$DOMLITE_CHROME`, `~/.cache/ms-playwright`, then the `PATH`
(`npx playwright install chromium` installs one).

## How it works

```mermaid
sequenceDiagram
    participant A as AI agent
    participant D as domlite (Rust)
    participant C as Chromium
    A->>D: act: 6 actions, 1 call
    loop each action
        D->>C: click, fill… (CDP)
        C-->>D: page settled
    end
    C-->>D: what changed
    D-->>A: ✓ 6/6 + compact index
```

1. The agent (Claude Code or any MCP client) sends the **whole task** in one `act` call.
2. domlite runs each action in Chromium through `agent.js`, a script injected into every page.
3. After each action it waits until the page **has reacted**: navigation, DOM quiet, fetch/XHR requests,
   timers. No fixed delay.
4. A MutationObserver tells it **what changed**; only that is rescanned.
5. The agent gets back a few thousand characters: `[id] role "label"`, grouped by area. Not the DOM, not a
   screenshot. One model round trip for the whole task.

## Architecture

```text
AI AGENT ── MCP (stdio) · HTTP API (127.0.0.1) · shell
RUST ENGINE
 ├── semantic DOM index       agent.js: roles, labels, values, shadow DOM (even closed), iframes
 ├── change detection         MutationObserver → rescan only if the DOM changed → + / - / ~ diff
 ├── batched execution        consecutive actions sent in a single Runtime.evaluate
 ├── element cache            WeakMap in the page, BTreeMap in Rust (index/filter without touching the page)
 ├── event-driven waits       navigation (CDP events), DOM quiet, pending fetch/XHR, the action's timers
 └── resource filtering       images, videos, fonts, ad/tracker networks blocked inside Chromium
CHROMIUM (chrome-headless-shell preferred)
```

Clicks are **direct** (synthetic `pointerdown/mousedown/mouseup` then `el.click()`): no scrolling, no mouse
movement, and they work even off screen. `mouse N` does a real mouse click if a site requires it.
`window.open` and `target=_blank` stay in the tab; `alert/confirm/prompt` never block (the message is
reported with `!`).

## Usage

With Claude Code (MCP server):

```bash
claude mcp add domlite -- /path/to/domlite/target/release/domlite mcp
```

Tools: `goto {url}` · `act {actions, settle?}` · `observe` · `index {filter?, limit?, refresh?}` ·
`text {id? | selector?, max?, from?}` · `read {urls[], max?}` (**parallel** reading, one tab per page) ·
`net {filter?, last?, full?}` (**JSON** responses received by the page: the data behind what is displayed).

HTTP API:

```bash
./target/release/domlite serve --port 7777
```

```bash
curl -s localhost:7777/goto?format=text -d '{"url":"https://en.wikipedia.org"}'
```

```bash
curl -s localhost:7777/act?format=text -d '{"actions":["fill 3 Rust", "press 3 Enter"]}'
```

Interactive shell (`goto URL`, `observe`, `index words`, `text [id]`, otherwise actions separated by `;`):

```bash
./target/release/domlite shell
```

Measure a site:

```bash
./target/release/domlite bench https://www.bbc.com/
```

Options: `--headful` (show the window), `--no-block` (load everything), `--block-css` (faster, approximate
visibility), `--no-sandbox`.

## Actions

A **target** is an id (`3`) or a quoted label (`"Add to basket"`, `"Add to basket"#2` for the 2nd match).
The action type narrows the search (`fill` → fields, `select` → lists, `check` → checkboxes). A label waits for
the element to appear, so a single `act` can span several pages.

| Action | Effect |
|---|---|
| `goto URL` · `back` · `forward` | navigation |
| `click TARGET` | direct click |
| `fill TARGET text` | fills instantly (React/Vue compatible) |
| `type TARGET text` | native typing (autocompletes) |
| `select TARGET Books` | option by value or label |
| `check TARGET` / `uncheck TARGET` | tick / untick |
| `press Enter` / `press TARGET Enter` / `press Ctrl+a` | real key press |
| `submit TARGET` · `hover TARGET` · `focus TARGET` · `clear TARGET` | |
| `scroll down/up/top/bottom` / `scroll TARGET` | |
| `text [max]` | reads the main content (no menus or buttons), frames included |
| `items [word]` | list items only (products, results, table rows) |
| `pages "Next" N` / `pages scroll N` | follows pagination (or infinite scroll) up to N pages and returns **every** item, without duplicates |
| `wait expected text` / `wait 500` | rarely needed: waits are automatic |
| `eval expression` | arbitrary JS, returns the value |
| `mouse TARGET` | real mouse click (fallback) |

A label target also matches the placeholder, the `title`, the `name` and the item's text; for `click`, if
there is no interactive element, the visible element whose text is exactly the one requested (sortable column
header, tab made of a `<span>`…).

The batch stops at the first error. After a navigation, it continues if the next actions target labels, and
stops if they target ids from the previous page.

Fewer turns for the model:
- **Optional step**: `?` suffix (`click? "Reject all"`); if the target is missing, the step is skipped
  (`→ absent, ignoré`) instead of stopping the batch. For banners and dialogs that don't always show up.
- **Label not found**: the error lists the closest labels with their id
  (`· proches : [55] link "Sharp Objects"`), or the elements of the right type if there are few: the model
  fixes it on the next turn without rereading the index.
- **Cookie banners rejected automatically** (most protective choice, never "accept"): rules for the common
  consent managers (Didomi, OneTrust, Cookiebot, Axeptio, Usercentrics, CookieYes, Complianz,
  tarteaucitron…), then a text fallback ("Reject all", "Continue without accepting", "Tout refuser"…) inside a
  cookie banner, shadow DOM included. "Accept or subscribe" walls are left alone. The response says so
  (`! cookies refusés automatiquement (OneTrust)`). `DOMLITE_KEEP_CONSENT=1` turns it off.
- **Parallel tasks**: `act {tasks: [[…], […]]}` runs 2 to 8 independent action lists at the same time, the
  1st in the main tab, the others in a fresh tab each (they start with `goto`, and the tab is closed at the
  end). Measured: the 5 tasks of `bench/tasks.py` (books, TodoMVC, loading, controls, Wikipedia) in 0.9–1.2 s
  and 1 call, versus 5.6 s and 5 calls one by one.

## Repeated tasks and recipes

Same procedure for several values: `{param}` placeholders in the actions and an `args` list, **a single
call**, each repetition checked with `check`:

```json
{"actions": ["goto shop.example", "fill \"Search\" {p}", "click \"OK\"", "items"],
 "args": [{"p": "shoes"}, {"p": "sweaters"}, {"p": "jackets"}], "check": "{p}"}
```

To reuse a procedure later, without the model:

| Tool / command | Effect |
|---|---|
| `flow_save {name, params?, check?}` | saves the last successful `act`; `params`: `{"shoes": "p"}` → `{p}` |
| `flow_run {name, args}` | replays it for one set or a list of sets of values |
| `flows` / `domlite flows` | lists the recipes |
| `domlite run NAME p=boots -- p=hats` | command-line replay (exit code 1 if a replay fails) |

Recipes live in `$DOMLITE_FLOWS`, otherwise `~/.local/share/domlite/flows/`.
10 checked searches: 45.5 s → 2.5 s of estimated total time (×18), see [BENCHMARK.md](BENCHMARK.md).

## Lists: one line per item

Repeated containers (product card, search result, table row, comment) are detected and rendered on one line:
clickable elements first, then the item's text. Duplicate links (image + title) are merged.

```text
• [55] It's Only the Himalayas · [57] button "Add to basket" — £45.17 In stock
• [58] Full Moon over Noah’s Ark · [60] button "Add to basket" — £49.43 In stock
```

After a sort or a move, the response shows `↕ nouvel ordre :` (new order) followed by the list in its new
order. On a page too long for the budget, the controls and pagination links (next, more, ›…) are always kept.

## Why it's fast

- **Tight waits**: one rendered frame, then DOM quiet (20 ms), fetch/XHR requests finished, the action's timers
  elapsed. Short timers (≤ 1 s) started by an action fire **immediately**, and CSS animations are turned off
  (`prefers-reduced-motion` + zero durations).
- **Loading indicators**: a spinner, "Loading…", `aria-busy` or a progress bar that appears after the action
  makes it wait (up to 15 s); if only a long timer from the action is still pending during that loading, it
  is fired right away (a simulated 5 s load takes ~0 s).
- **Navigation detected exactly** (`navigate` API, form submission) instead of fixed delays.
- **One call = the whole task** thanks to label targets and automatic waiting for elements.
- **Parallel reading** in tabs prepared in advance, **without JS** (falls back to JS if the page is empty).
- Chromium **pre-warmed** when the server starts.

## More measurements

See [BENCHMARK.md](BENCHMARK.md); rerun with `python3 bench/compare.py <old_binary> <new_binary>`.

| Scenario | Execution v1 → v2 | Calls | Characters returned |
|---|---|---|---|
| Demo shop: search + 3 filters | 543 → **33 ms (×16)** | 2 → 1 | 854 → 799 |
| Wikipedia: search + read | 751 → 570 ms | 3 → 1 | 24,177 → **4,804** |
| Read 5 articles | 1,483 → **459 ms** | 10 → 1 | 66,897 → **8,118** |

`python3 bench/tasks.py`: 10 complex tasks on real sites (pagination, React app, spinner, field enabled
after a delay, alerts, sorted table, frames, multi-hop Wikipedia), **10/10 in one call each**.

`DOMLITE_TRACE=1` prints the duration of each phase (navigation, wait, scan).

## Known limitations

- Cross-origin iframes are not indexed (ads, payment widgets).
- A custom `<select>` (made of divs) is driven with `click`, not `select`.
- Timers ≤ 1 s created by an action fire **immediately**, and the page clock moves forward by the same amount
  (as if the user had waited). An undo window longer than one second is never skipped ahead.
- `click` / `fill` on a disabled element: waits 3 s for it to become enabled, then fails (`✗ [id] désactivé`);
  `fill` on a read-only field: fails immediately.
- Waiting tracks timers ≤ 1 s created by the action and requests < 2 s; slower rendering is picked up with
  `wait text` or `observe`.
- The server shuts down cleanly on SIGTERM / Ctrl+C (Chromium and temporary profile included); on Linux,
  Chromium also dies if domlite is killed abruptly.
- When the site itself is slow (e.g. Wikipedia's search engine, ~400 ms), it sets the floor.
- Ids restart from 1 on every new page (the `# title — url` header says so).

## Note on the output language

domlite's messages to the agent (`liens :`, `proches :`, `désactivé`, `nouvel ordre`…) are short French
words, chosen to keep each response compact. Models read them without trouble.

## FAQ

**What is domlite?**
A browser for AI agents: a single Rust binary that drives Chromium and exposes it as an MCP server (plus an
HTTP API and a shell). The agent sees a compact list of the page's interactive elements, acts on them by label,
and gets back only what changed.

**How is domlite different from Playwright MCP?**
Playwright MCP sends an accessibility snapshot after each step and the agent usually needs 4 to 10 tool calls
for a task. domlite runs the whole task (fill, select, tick, click, change page, read) in one `act` call, waits
on real events instead of fixed delays, and returns a few thousand characters. Measured on the same machine:
19 to 27× faster on dynamic pages, see [BENCHMARK.md](BENCHMARK.md).

**How is it different from agent-browser?**
agent-browser is a CLI that the agent calls step by step. domlite batches steps, keeps `alert()` messages,
rejects cookie banners on its own, reads several pages in parallel, and on 14 real sites returns 2,200 to 3,800 characters per page versus
7,000 to 66,000.

**Does it work with Cursor, Claude Desktop, VS Code or Codex?**
Yes. Any client that speaks the Model Context Protocol over stdio can run `domlite mcp`; see
[Other MCP clients](#other-mcp-clients-claude-desktop-cursor-vs-code-codex-windsurf).

**Does it need Node.js or Python?**
No. One Rust binary and a Chromium (or the Docker image, which includes both).

**Can it scrape or fill forms on many pages without the model?**
Yes: `read` reads several URLs in parallel, `act` takes a list of values, and recipes (`flow_save`,
`domlite run`) replay a saved procedure from the command line with no AI at all.

**Does it take screenshots?**
No. The agent works from text (`[id] role "label"`), which is far cheaper in tokens than images and does not
need a vision model.

**Is it free?**
Yes, MIT license, commercial use included.

## License

[MIT](LICENSE): free for any use, commercial included.
