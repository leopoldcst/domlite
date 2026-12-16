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
  <a href="https://glama.ai/mcp/servers/leopoldcst/domlite"><img src="https://glama.ai/mcp/servers/leopoldcst/domlite/badges/score.svg" alt="domlite MCP server on Glama"></a>
</p>

<p align="center">
  <a href="https://leopoldcst.github.io/domlite/">Website</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#domlite-vs-playwright-mcp-and-agent-browser">Benchmarks</a> ·
  <a href="#documentation">Docs</a> ·
  <a href="#faq">FAQ</a>
</p>

**domlite (domlite MCP) is an open-source browser automation MCP server for AI agents, written in Rust.** It drives a headless
Chromium over the Chrome DevTools Protocol and lets an LLM agent (Claude Code, Claude Desktop, Cursor, VS Code,
Codex, Windsurf, Gemini CLI or any MCP client) browse, fill forms, click and read web pages in **one tool call per
task**. It is a fast alternative to Playwright MCP and agent-browser.

<p align="center">
  <img src="assets/demo-wikipedia.gif" alt="An AI agent walks through Wikipedia (Rust → Mozilla → Firefox) in a single domlite call" width="900">
</p>

## Why domlite

- **One task = one call.** The agent sends every step (fill, select, tick, click, change page, read) in a single
  `act`, targeting elements by their visible label. Playwright MCP typically needs 4 to 10 calls for the same
  task, and each call is a model round trip of several seconds.
- **Exact waits, no fixed delays.** domlite waits for the end of the page's reaction: navigation, DOM quiet,
  fetch/XHR requests, timers, spinners. **3 to 27× faster** than the best competitor on interactive pages,
  even when the competitors wait for the result text instead of a fixed idle time.
- **Far less text to read.** A compact index of the interactive elements, then only what changed: 2,200 to
  3,800 characters per page on 14 real sites, versus 7,000 to 66,000 for agent-browser. No DOM dump, no
  screenshots.
- **Nothing gets lost.** `alert()` messages, shadow DOM (even closed), same-origin iframes, styled checkboxes,
  React/Vue inputs. Cookie banners are rejected automatically, with the most protective choice.
- **Parallel and repeated work without the model.** Read several pages at once, run up to 8 tasks in parallel,
  or replay a saved procedure from the command line with no AI at all.
- **A single Rust binary.** No Node.js, no Python; a Docker image includes Chromium.

## Example: one call, five actions

The agent sends a search, a category, a checkbox and a click in one `act` (the demo shop page is in French, so
the labels are too):

```text
goto localhost:8766 ; fill "Rechercher" chaussures ; select "Catégorie" Livres ; check "En stock" ; click "Appliquer les filtres"
```

What it gets back, in 33 ms:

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

Each line is `[id] role "label"` followed by its state, grouped by page area. The full format is in
[docs/output-format.md](docs/output-format.md).

## Quick start

One line installs domlite and a headless Chromium (Linux and macOS, no Rust, Node or Python needed):

```bash
curl -fsSL https://raw.githubusercontent.com/leopoldcst/domlite/main/install.sh | sh
```

Then add it to Claude Code:

```bash
claude mcp add domlite -- ~/.local/bin/domlite mcp
```

The script puts the binary in `~/.local/bin` and
[chrome-headless-shell](https://developer.chrome.com/blog/chrome-headless-shell) in `~/.cache/domlite`. It
skips the Chromium download if you already have one, and prints the exact line for your MCP client.
On a server, in WSL or in a container, it also prints the one command that installs the system libraries
Chromium needs. Run it again to update.

<details>
<summary>Other ways to install: Docker, from source</summary>

With Docker (Chromium included):

```bash
docker build -t domlite https://github.com/leopoldcst/domlite.git
```

```bash
claude mcp add domlite -- docker run -i --rm domlite
```

From source, with Rust installed:

```bash
cargo install --locked --git https://github.com/leopoldcst/domlite
```

Without the install script, domlite looks for Chromium in `--chrome`, `$DOMLITE_CHROME`, `~/.cache/domlite`,
`~/.cache/ms-playwright`, then the `PATH` (`npx playwright install chromium` installs one).

</details>

### Other MCP clients (Claude Desktop, Cursor, VS Code, Codex, Windsurf…)

domlite is a standard MCP server over stdio: `domlite mcp`. Most clients take the same JSON block
(use the full path printed by the install script; desktop apps don't see your shell's `PATH`):

```json
{
  "mcpServers": {
    "domlite": { "command": "/home/you/.local/bin/domlite", "args": ["mcp"] }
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
| Codex CLI | `codex mcp add domlite -- ~/.local/bin/domlite mcp` |

With Docker, use `"command": "docker", "args": ["run", "-i", "--rm", "domlite"]`.

domlite also runs as an HTTP API (`domlite serve`) and an interactive shell (`domlite shell`):
see [docs/usage.md](docs/usage.md).

## How it works

<p align="center"><img src="assets/how-it-works.svg" alt="How domlite works: one act call, each action runs in Chromium and waits for the page to settle, only what changed is returned" width="880"></p>

1. The agent (Claude Code or any MCP client) sends the **whole task** in one `act` call.
2. domlite runs each action in Chromium through `agent.js`, a script injected into every page.
3. After each action it waits until the page **has reacted**: navigation, DOM quiet, fetch/XHR requests,
   timers. No fixed delay.
4. A MutationObserver tells it **what changed**; only that is rescanned.
5. The agent gets back a few thousand characters, grouped by area. One model round trip for the whole task.

Architecture, wait rules and known limitations: [docs/architecture.md](docs/architecture.md).

## domlite vs Playwright MCP and agent-browser

Compared with [agent-browser](https://github.com/vercel-labs/agent-browser) (Vercel, 0.45.1) and
[Playwright MCP](https://github.com/microsoft/playwright-mcp) (Microsoft, 0.0.87): same machine, same
Chromium, median of 5 runs, **result checked on every run**. Every tool waits for the result itself (text
visible), not for a fixed idle time.

| Scenario (best mode of each tool) | domlite | agent-browser | Playwright MCP |
|---|---|---|---|
| Shop: search + 3 filters | **29 ms** · 1 call | 616 ms | 838 ms · 4 calls |
| 2-page flow + JS alert | **34 ms** | ✗ alert message lost | 922 ms |
| Dynamic page (fetch) | **30 ms** | 83 ms | 600 ms |
| Read 5 articles | **169 ms** · 8k chars | 1,621 ms · 258k chars | 1,131 ms · 8.6k chars |
| 2 pages, every book | **192 ms** | 227 ms | 846 ms |
| Wikipedia: search + read | 917 ms · 4.7k chars | **842 ms** · 45k chars | 1,184 ms · 2k chars |

To be fair:
- On the shop, part of the gap comes from the demo's 300 ms debounce timer: domlite fires timers ≤ 1 s set by
  an action at once (the page clock moves forward accordingly), the others actually wait for it.
- When the site's own network time dominates (Wikipedia, remote pagination), the three tools are within ±30% of
  each other from one run to the next, and agent-browser sometimes wins.

Correctness is tested apart from speed: 45 trap pages (`bench/pieges.py`) and random action sequences checked
against the page's real state (`bench/fuzz.py`, ~2,400 episodes with no discrepancy).
Methodology and every result: [BENCHMARK.md](BENCHMARK.md).

## Tools and actions

MCP tools: `goto` · `act` · `observe` · `index` · `text` · `read` (parallel reading) · `net` (JSON responses
received by the page) · `flow_save` · `flow_run` · `flows`.

Main actions inside `act`, chained with `;`:

| Action | Effect |
|---|---|
| `goto URL` · `back` | navigation |
| `click "label"` · `fill "label" text` · `select "label" option` · `check "label"` | act on an element by label or id |
| `press Enter` | real key press |
| `text` · `items` | read the main content, or only the list items (products, results, rows) |
| `pages "Next" 5` | follow pagination and return every item |
| `click? "Reject all"` | optional step: skipped if absent |

All actions and targeting rules: [docs/actions.md](docs/actions.md).

## Documentation

| Page | Contents |
|---|---|
| [Actions](docs/actions.md) | every action, label targeting, optional steps, cookie banners |
| [Output format](docs/output-format.md) | what the agent reads: markers, diffs, lists, size budget |
| [Usage](docs/usage.md) | MCP tools, HTTP API, shell, command-line options, environment variables |
| [Parallel tasks and recipes](docs/recipes.md) | parallel tasks, lists of values, replay without the model |
| [Architecture](docs/architecture.md) | engine design, why it's fast, known limitations |
| [Benchmarks](BENCHMARK.md) | methodology and full results |

## FAQ

**What is domlite?**
A browser for AI agents: a single Rust binary that drives Chromium and exposes it as an MCP server (plus an
HTTP API and a shell). The agent sees a compact list of the page's interactive elements, acts on them by label,
and gets back only what changed.

**How is domlite different from Playwright MCP?**
Playwright MCP sends an accessibility snapshot after each step and the agent usually needs 4 to 10 tool calls
for a task. domlite runs the whole task (fill, select, tick, click, change page, read) in one `act` call, waits
on real events instead of fixed delays, and returns a few thousand characters. Measured on the same machine:
3 to 27× faster than the best competitor on interactive pages, see [BENCHMARK.md](BENCHMARK.md).

**How is it different from agent-browser?**
agent-browser is a CLI that the agent calls step by step. domlite batches steps, keeps `alert()` messages,
rejects cookie banners on its own, reads several pages in parallel, and on 14 real sites returns 2,200 to 3,800
characters per page versus 7,000 to 66,000.

**Does it work with Cursor, Claude Desktop, VS Code or Codex?**
Yes. Any client that speaks the Model Context Protocol over stdio can run `domlite mcp`; see
[Other MCP clients](#other-mcp-clients-claude-desktop-cursor-vs-code-codex-windsurf).

**How do I install it?**
`curl -fsSL https://raw.githubusercontent.com/leopoldcst/domlite/main/install.sh | sh` installs the binary and a
headless Chromium on Linux or macOS. Docker and `cargo install` also work, see [Quick start](#quick-start).

**Does it need Node.js or Python?**
No. One Rust binary and a Chromium (the install script fetches one; the Docker image includes both).

**Can it scrape or fill forms on many pages without the model?**
Yes: `read` reads several URLs in parallel, `act` takes a list of values, and recipes (`flow_save`,
`domlite run`) replay a saved procedure from the command line with no AI at all. See
[docs/recipes.md](docs/recipes.md).

**Does it take screenshots?**
No. The agent works from text (`[id] role "label"`), which is far cheaper in tokens than images and does not
need a vision model.

**Why are some output words in French?**
Messages to the agent (`liens :`, `proches :`, `désactivé`…) are short French words, chosen to keep each
response compact. Models read them without trouble.

**Is it free?**
Yes, MIT license, commercial use included.

## Contributing

Issues and pull requests are welcome. Before a pull request, build with `cargo build --release` and run
`python3 bench/pieges.py`: every trap page in `demo/pieges/` must still pass. `python3 bench/fuzz.py` plays
random action sequences and checks the page's real state after each one.

## License

[MIT](LICENSE): free for any use, commercial included.
