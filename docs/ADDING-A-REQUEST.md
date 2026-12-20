# How to add a plain-English request

A request such as "what is using port 8080" becomes a command in three tiers:

1. **Rules** (`vaanam/recipes.py` `PATTERNS`, read by `vaanam/nl.py` `Router.quick`): a regular
   expression on the normalised line. Instant.
2. **On-device model** (`vaanam-router`): picks one of the functions in `router/schema.py`
   and copies its value from the line. `vaanam/routermap.py` turns that into a command.
3. **The user's AI model**, if one is configured.

The command text always comes from the reviewed tables. The model never writes it.

## Case A: a new way to say something that exists (most cases)

Nothing to do for the model tier if the model already understands it. Try it:
```
rust/router/target/release/vaanam-router --model router/out/final "your new sentence"
```
If the answer is right, add nothing. If you want it instant, add or widen a pattern in
`recipes.PATTERNS` and add a check in `tools/unit.py`.

## Case B: a new command for an existing kind of request

Edit the pattern's `"cmd"` (Linux) and `"mac"` (macOS) in `vaanam/recipes.py`.
Both systems must have a command, or `"mac": None`. Add unit checks for both
(set `VAANAM_TEST_OS=macos` in the check to get the macOS answer).

## Case C: a new tool to install

Add an entry to `recipes.RECIPES`: `names` (ways people say it, with common misspellings),
`desc`, `check` (the program name), `methods` (in order of preference; each has `need` = the
program that must exist, and `cmd`), and if you can `uninstall` and `update`.
Put a `brew` method last so Linux still prefers `apt`.

## Case D: a new kind of request (a new function)

This is the big one. All of these must change together:

1. `router/schema.py`: add the function (name, 0 or 1 argument, description) to `FUNCTIONS`.
2. `vaanam/recipes.py`: a pattern with the command for Linux and macOS.
3. `vaanam/routermap.py`: map the function to that pattern in `to_answer` (or to an app action in
   `to_intent`). Check the slot value (port = digits, unit and host = safe characters).
4. `rust/router/src/lib.rs`: the argument kind of the new function (`arg_kind()` and `enum ArgKind`), so the decoder knows
   what a valid value is.
5. Training data: `router/gen_data.py` makes templates for the new function. Then train one more
   round and export (`router/README.md`). Without this step the model never picks the new function.
6. Check sets: add 3 to 5 hand-written requests for it to a NEW file in `router/human/`.
   Do not edit `human3.jsonl`.
7. Unit checks in `tools/unit.py` and `cargo test`.

## Safety rules for every command

- The value from the user's line goes through a check and through quoting (`routermap._quote`,
  `routermap.quote_path`). Never paste a raw value into a command.
- A command that deletes, kills, installs or needs `sudo` is only written on the line. Never run it.
- A value that is not in the typed line is refused (`routermap._guard`).
- No command may download and run a script, except the official installers already in `RECIPES`.
