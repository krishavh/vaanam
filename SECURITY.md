# Security Policy

## 1. Report a problem

Write to support@genwhy.ai. Please say what you did, what happened, the version
(`vaanam-rs --version`) and your system.

If the problem puts users at risk, do not open a public issue. Write to the address above first.

This is a home project. We answer when we can; there is no fixed time.

## 2. What Vaanam does with your data

- No account. No telemetry. Nothing is sent anywhere unless you set it up.
- The app talks only to the servers named in your config.
- Type-ahead reads the line from the screen, never from key strokes, so passwords are never seen.
- A command suggested by the AI is inserted at the prompt. It is not run until you press Enter.
- Text goes to an AI endpoint only when you ask for a command or an explanation, and only to the
  endpoint in your config (`ai.base_url`, or `VAANAM_AI_URL` / `OPENAI_BASE_URL`). If no endpoint
  is set, nothing is sent.
- Voice: the microphone is open only between Ctrl+Shift+M and the end of the sentence. Speech
  goes to the speech-to-text server in your config (`voice.stt_url`): a local server on your
  machine, or an http endpoint if you set one. Text-to-speech is optional and local.
- Cluster checks are one TCP connect per interval, to the clusters in your config.
- Importing settings from another terminal reads local files only. Nothing leaves your computer.
- Quick decisions (`--decide`) use a rule list. No model, no network.
- `local.json` is read-only for the app. It is never written.
- The Rust window saves the session to `session.json` in the config folder (mode 600): tabs,
  split layout, folders and the last screen text of each pane. Text that looks like a key or a
  token is replaced with `[hidden]` first. This is a filter, not a promise. Set
  `"restore_scrollback": false` to save no screen text, or `"restore_session": false` to save
  nothing.
- The Rust window keeps a list of your commands of the day in `~/.local/share/vaanam/day.jsonl`
  (mode 600, 90 days). Lines that look like they hold a secret, and commands that start with a
  space, are not stored. Set `"day_stars": false` to stop writing it, and delete the file to remove
  the list.
- Fix-it reads the output of a failed command. It does not trust that output: only plain words from
  it can reach the suggestion.
- Shell hooks: the window starts bash and zsh with small hooks in `~/.local/share/vaanam/shell/`,
  so it knows each command, its result and its time. Set `"shell_integration": false`, or
  `VAANAM_SHELL_INTEGRATION=0` for one start, to turn them off.

## 3. Safety features, and what they are not

- The confirm step before a destructive command ("Enter again to run") is a seat belt, not a
  sandbox. It lowers the chance of a mistake; it does not stop a command you confirm.
- A rule list cannot know every dangerous command. A command it does not flag may still be
  harmful.
- A suggested command is only inserted, never run. You still press Enter yourself.
- Voice can run window actions and start an ssh session to a host from your own ssh config.
  It does nothing else.
- The on-device router picks a function name and slots from your words. It never writes a
  command; the command comes from a reviewed table.

## 4. Supported versions

The newest commit of the main branch. Older builds do not get fixes.
