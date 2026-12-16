# Using domlite: MCP tools, HTTP API, shell and options

Back to the [README](../README.md).

## MCP tools

Start the server with `domlite mcp` (stdio). Client setup is in the
[README](../README.md#other-mcp-clients-claude-desktop-cursor-vs-code-codex-windsurf).

| Tool | Effect |
|---|---|
| `goto {url}` | opens a page, returns its index |
| `act {actions, settle?}` | runs a list of [actions](actions.md) in one call; also `tasks` (parallel) and `args` (list of values), see [recipes](recipes.md) |
| `observe` | current state of the page |
| `index {filter?, limit?, refresh?}` | the element index, filtered by word if needed |
| `text {id? \| selector?, max?, from?}` | reads the main content or one element |
| `read {urls[], max?}` | reads several pages **in parallel**, one tab per page |
| `net {filter?, last?, full?}` | **JSON** responses received by the page: the data behind what is displayed |
| `flow_save` · `flow_run` · `flows` | save and replay a procedure, see [recipes](recipes.md) |

## HTTP API

```bash
./target/release/domlite serve --port 7777
```

```bash
curl -s localhost:7777/goto?format=text -d '{"url":"https://en.wikipedia.org"}'
```

```bash
curl -s localhost:7777/act?format=text -d '{"actions":["fill 3 Rust", "press 3 Enter"]}'
```

The server listens on 127.0.0.1 only.

## Interactive shell

`goto URL`, `observe`, `index words`, `text [id]`, otherwise actions separated by `;`:

```bash
./target/release/domlite shell
```

## Measure a site

```bash
./target/release/domlite bench https://www.bbc.com/
```

## Options

| Option | Effect |
|---|---|
| `--headful` | show the window |
| `--no-block` | load everything (images, fonts, trackers are blocked by default) |
| `--block-css` | faster, approximate visibility |
| `--no-sandbox` | for containers |
| `--chrome PATH` | Chromium to use |

## Install script options

`install.sh` reads `DOMLITE_INSTALL_DIR` (where to put the binary, default `~/.local/bin`) and
`DOMLITE_SKIP_CHROMIUM=1` (never download Chromium):

```bash
curl -fsSL https://raw.githubusercontent.com/leopoldcst/domlite/main/install.sh | DOMLITE_INSTALL_DIR="$HOME/bin" sh
```

## Environment variables

| Variable | Effect |
|---|---|
| `DOMLITE_CHROME` | Chromium to use (otherwise `~/.cache/domlite`, `~/.cache/ms-playwright`, then the `PATH`) |
| `DOMLITE_CHROME_ARGS` | extra Chromium flags |
| `DOMLITE_KEEP_CONSENT=1` | do not reject cookie banners |
| `DOMLITE_FLOWS` | recipes folder (default `~/.local/share/domlite/flows/`) |
| `DOMLITE_TRACE=1` | duration of each phase (navigation, wait, scan) on stderr |
