# domlite actions reference

Every action below can be chained in a single `act` call (MCP), a single `/act` request (HTTP) or one line of
the shell, separated by `;`. Back to the [README](../README.md).

## Targets

A **target** is an id (`3`) or a quoted label (`"Add to basket"`, `"Add to basket"#2` for the 2nd match).
The action type narrows the search (`fill` → fields, `select` → lists, `check` → checkboxes). A label waits for
the element to appear, so a single `act` can span several pages.

A label target also matches the placeholder, the `title`, the `name` and the item's text. For `click`, if
there is no interactive element, it falls back to the visible element whose text is exactly the one requested
(sortable column header, tab made of a `<span>`…).

## All actions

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

Clicks are **direct** (synthetic `pointerdown/mousedown/mouseup` then `el.click()`): no scrolling, no mouse
movement, and they work even off screen. `mouse TARGET` does a real mouse click when a site requires it.
`window.open` and `target=_blank` stay in the tab; `alert/confirm/prompt` never block (the message is
reported with `!`).

## How a batch runs

The batch stops at the first error. After a navigation, it continues if the next actions target labels, and
stops if they target ids from the previous page (ids restart from 1 on every new page).

## Fewer turns for the model

- **Optional step**: `?` suffix (`click? "Reject all"`). If the target is missing, the step is skipped
  (`→ absent, ignoré`) instead of stopping the batch. For banners and dialogs that don't always show up.
- **Label not found**: the error lists the closest labels with their id
  (`· proches : [55] link "Sharp Objects"`), or the elements of the right type if there are few. The model
  fixes it on the next turn without rereading the index.
- **Cookie banners rejected automatically**, always with the most protective choice, never "accept": rules for
  the common consent managers (Didomi, OneTrust, Cookiebot, Axeptio, Usercentrics, CookieYes, Complianz,
  tarteaucitron…), then a text fallback ("Reject all", "Continue without accepting", "Tout refuser"…) inside a
  cookie banner, shadow DOM included. "Accept or subscribe" walls are left alone. The response says so
  (`! cookies refusés automatiquement (OneTrust)`). `DOMLITE_KEEP_CONSENT=1` turns it off.
- **Parallel tasks** and **lists of values**: see [Repeated tasks and recipes](recipes.md).
