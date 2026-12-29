# Contributing

Thank you for looking. Small, focused changes are easiest to take.

## Set up

Rust 1.90 or later, Node 20 or later, a Mac.

```bash
cd apps/desktop && npm ci && npm run build && cd ../..
cargo run -p weir-cli -- serve --ui apps/desktop/dist --home /tmp/weir --data /tmp/weir-data
```

Open the address it prints, then **See a demo first**. Nothing touches your real `~/Weir`, and no model is called. For a window that reloads while you edit, run `npm run dev` beside it with `--port 4317`.

## Before a pull request

```bash
./scripts/check.sh
```

It formats, lints and tests everything, kills the engine in the middle of runs, and presses through the window in a real browser.

If you touch how the tools are run or how work goes back, also run [the real Claude Code and Codex against stand-ins](scripts/tools). It costs nothing.

## With Weir itself

Weir can work on Weir. Add your clone as a repository with these settings, and use any pipeline that ends in a pull request. Agents read [AGENTS.md](AGENTS.md) on their own.

```yaml
commands:
  test: npm ci --prefix apps/desktop && npm run build --prefix apps/desktop && ./scripts/check.sh
protected:                     # a person always looks at these
  - crates/weir-core/src/{sandbox,secrets,access,address,people,engine,git,proc}.rs
  - crates/weir-core/src/runner/**
  - scripts/**
```

A run takes about 3 GB of disk and two and a half minutes for the check, because every checkout is built from the beginning. Set **Runs at the same time** to what your disk can hold. The app that you work with stays the one you have built last, so a change cannot break the run that makes it.

## What matters here

- **Extensions first.** A new service belongs in an extension, not in the core. If the contract is missing something you need, open an issue about the contract.
- **A guarantee needs a test.** If you touch the engine, approvals or the sandbox, add the test that fails without your change.
- **Plain words**, in both languages. `t("한국어", "English")` keeps them side by side. Say what happens and what to do next.
- **Few dependencies.** Each one is something every user has to trust.

By contributing you agree that your work is licensed under Apache 2.0.
