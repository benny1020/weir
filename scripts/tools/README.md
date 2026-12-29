# The real tools, with stand-ins behind them

```bash
cargo build -p weir-cli && node --test scripts/tools/tools.test.mjs
```

This runs the Claude Code and Codex that are installed on this computer. Behind them are models that are made up (`models.mjs`) a GitHub that is made up (`github.mjs`) and a GitLab that is made up (`gitlab.mjs`), a server that takes real pushes. It costs nothing, needs no sign-in, and leaves your own settings and conversations alone, because the tools get a home folder of their own. Without both tools it is skipped.

What it goes through, with each tool where that makes a difference:

- The four pipelines that come with the app, from the request to the end.
- Talking with an agent after the end, in the conversation it had, and going back to a step in both ways.
- A review that says no: what it found reaches the developer, the reviewer is reminded of it, and a person is called when it does not end.
- On GitHub and on GitLab: a pull request whose checks fail, that is corrected, squashed and merged, followed by a second one. Then one that conflicts with what somebody else has merged.
- A key that is refused, an empty balance and a model that is not there, each told apart. A run that stopped at a limit goes on with another connection.
- The key of a connection is the only one used. No command of an agent sees it, and it is in no file.

Run it after an update of Claude Code or Codex. What changes there shows up here first.
