# Parallel tasks, repeated tasks and recipes

Ways to do more work without going back to the model. Back to the [README](../README.md).

## Parallel tasks

`act {tasks: [[…], […]]}` runs 2 to 8 independent action lists at the same time: the 1st in the main tab, the
others in a fresh tab each (they start with `goto`, and the tab is closed at the end).

Measured: the 5 tasks of `bench/tasks.py` (books, TodoMVC, loading, controls, Wikipedia) in 0.9–1.2 s and
1 call, versus 5.6 s and 5 calls one by one.

## Same procedure, several values

`{param}` placeholders in the actions and an `args` list, **a single call**, each repetition checked with
`check`:

```json
{"actions": ["goto shop.example", "fill \"Search\" {p}", "click \"OK\"", "items"],
 "args": [{"p": "shoes"}, {"p": "sweaters"}, {"p": "jackets"}], "check": "{p}"}
```

## Recipes: replay without the model

| Tool / command | Effect |
|---|---|
| `flow_save {name, params?, check?}` | saves the last successful `act`; `params`: `{"shoes": "p"}` → `{p}` |
| `flow_run {name, args}` | replays it for one set or a list of sets of values |
| `flows` / `domlite flows` | lists the recipes |
| `domlite run NAME p=boots -- p=hats` | command-line replay (exit code 1 if a replay fails) |

Recipes live in `$DOMLITE_FLOWS`, otherwise `~/.local/share/domlite/flows/`.

10 checked searches: 45.5 s → 2.5 s of estimated total time (×18), see [BENCHMARK.md](../BENCHMARK.md).
