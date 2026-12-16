# How domlite works: architecture and waits

Back to the [README](../README.md).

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

| File | Role |
|---|---|
| `src/agent.js` | injected into every document before the page's scripts: scan, diff, actions, label targeting, waits, text reading, JSON capture |
| `src/engine.rs` | CDP session per tab (navigate, eval, settle) and the engine (cache, `act`, parallel `read`) |
| `src/render.rs` | Rust element cache and the text format |
| `src/cdp.rs` · `src/browser.rs` | CDP WebSocket client, Chromium launch |
| `src/flows.rs` | recipes and replay over a list of values |
| `src/service.rs` · `src/mcp.rs` · `src/http.rs` | MCP tools, stdio server, HTTP API |

## Why it's fast

- **Tight waits**: one rendered frame, then DOM quiet (20 ms), fetch/XHR requests finished, the action's timers
  elapsed. Short timers (≤ 1 s) started by an action fire **immediately**, and CSS animations are turned off
  (`prefers-reduced-motion` + zero durations).
- **Loading indicators**: a spinner, "Loading…", `aria-busy` or a progress bar that appears after the action
  makes it wait (up to 15 s). If only a long timer from the action is still pending during that loading, it
  is fired right away (a simulated 5 s load takes ~0 s).
- **Navigation detected exactly** (`navigate` API, form submission) instead of fixed delays.
- **One call = the whole task** thanks to label targets and automatic waiting for elements.
- **Batched execution**: consecutive actions go to the page in a single `Runtime.evaluate`.
- **Parallel reading** in tabs prepared in advance, **without JS** (falls back to JS if the page is empty).
- Chromium **pre-warmed** when the server starts; images, fonts and trackers blocked.

`DOMLITE_TRACE=1` prints the duration of each phase (navigation, wait, scan).

## Known limitations

- Cross-origin iframes are not indexed (ads, payment widgets).
- A custom `<select>` (made of divs) is driven with `click`, not `select`.
- Timers ≤ 1 s created by an action fire **immediately**, and the page clock moves forward by the same amount
  (as if the user had waited). An undo window longer than one second is never skipped ahead.
- `click` / `fill` on a disabled element waits 3 s for it to become enabled, then fails (`✗ [id] désactivé`);
  `fill` on a read-only field fails immediately.
- Waiting tracks timers ≤ 1 s created by the action and requests < 2 s; slower rendering is picked up with
  `wait text` or `observe`.
- Content a page renders with timers **after** its `load` event (Bing's feed, a TinyMCE editor on a cold cache)
  is not waited for by `goto`: it appears in the next call's answer. A page that is still blank after loading (anti-bot challenge that redirects
  in JS) is waited for, 5 s at most.
- The cookie auto-decline never clicks a "pay or accept" button ("Refuser et s'abonner"): the banner stays open
  and the answer says so.
- When the site itself is slow (e.g. Wikipedia's search engine, ~400 ms), it sets the floor.
- Ids restart from 1 on every new page (the `# title — url` header says so).
- The server shuts down cleanly on SIGTERM / Ctrl+C (Chromium and temporary profile included); on Linux,
  Chromium also dies if domlite is killed abruptly.
