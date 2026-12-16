# What the agent reads: domlite output format

domlite never sends the DOM or a screenshot. The agent gets a compact text index of the interactive elements,
grouped by page area, then only what changed. Back to the [README](../README.md).

## Elements

```text
## form
[3] input "Rechercher un produit" = "chaussures"
[5] select "Catégorie" = "Livres" {Toutes|Livres|Jeux}
[7] checkbox [x] "En stock uniquement"
## main
[11] button "Ajouter au panier" ‹chaussures n°1 — 10 €›
```

Each line is `[id] role "label"`, then the state:

| Marker | Meaning |
|---|---|
| `= "value"` | current value of a field |
| `[x]` | ticked |
| `{a\|b\|c}` | options of a list |
| `(ouvert)` | open |
| `(actuel)` | current (page, tab) |
| `*requis` | required |
| `(désactivé)` | disabled |
| `⚠ "message"` | validation error |
| `↗domain` | link to another domain |
| `‹context›` | context, for duplicate labels |

`## zone` lines group elements by area (header, nav, form, main, dialog…).

## Header and messages

`act` starts with `✓ n/n` (all actions done), `✗` (an action failed: the line below says which and why) or
`⚠ k/n` (a navigation made the remaining actions' ids stale: they were not run, re-run them on the new page).

The header gives the title, URL, element count, scroll position, `HTTP 404` when relevant, the focused
element and any **open modal**. `role=alert/status` messages and `alert()` show up as `! …` lines.

## Diffs

After an action, only what changed is returned: `+` added, `-` removed, `~` modified. After a sort or a move,
the response shows `↕ nouvel ordre :` (new order) followed by the list in its new order.

## Lists: one line per item

Repeated containers (product card, search result, table row, comment) are detected and rendered on one line:
clickable elements first, then the item's text. Duplicate links (image + title) are merged.

```text
• [55] It's Only the Himalayas · [57] button "Add to basket" — £45.17 In stock
• [58] Full Moon over Noah’s Ark · [60] button "Add to basket" — £49.43 In stock
```

Consecutive links are listed inline (`liens : [9] Début · [10] Histoire`).

## Size budget

On a big page the index is capped (~2,500 characters), keeping the controls, the pagination links (next,
more, ›…) and what is on screen. The rest is found with `index filter="word"`.

## Why some words are in French

The messages to the agent (`liens :`, `proches :`, `désactivé`, `nouvel ordre`…) are short French words,
chosen to keep each response compact. Models read them without trouble.
