# Working on Weir

Weir runs pipelines of agents that people supervise: a Rust core, a window in React, and extensions that talk JSON lines. [docs/architecture.md](docs/architecture.md) says where everything is. Read the part you change.

## Check

`./scripts/check.sh` checks everything in parts that run side by side. It needs `npm ci` and `npm run build` in `apps/desktop` once. While you work, run the part you touch: `cargo test -p weir-core --test flow`, `npm test` in `apps/desktop`, or `node --test extensions/tests/*.test.mjs`.

Inside a run of Weir the tests of the sandbox leave themselves out, because macOS puts no sandbox into another. The checks of the pull request run them. If you change `sandbox.rs` or `runner/`, say in the result that these are still to be seen.

## What belongs together

These are found by a test when they come apart, so change them in one go.

- **Every sentence has both languages.** In the window `t("한국어", "English")`. A sentence of the core, or of the GitHub and GitLab extensions, is English in the code and has its Korean in `apps/desktop/src/lib/said.ko.ts`.
- **The kit is copied.** After a change to `templates/scaffold/weir.mjs` or `weir.d.mts`, copy both into `extensions/{github,gitlab,http-notify}/`. `weir.py` can do the same as `weir.mjs`.
- **A new file in a bundled extension** goes into `EXTENSIONS` in `crates/weir-core/src/api/setup.rs`. A change to its behaviour raises its `version`.
- **A new value that expressions can read** goes into `Core::values` and into the lists in `check.rs`.

Nothing finds these, so look yourself.

- **Documents come in pairs**: `docs/x.md` and `docs/x.ko.md`, `README.md` and `README.ko.md`. What a person sees or writes in YAML is described there.
- **The picture of the whole** in the README is drawn by `node scripts/overview.mjs`, for both languages and for light and dark pages at once.
- **Templates come in pairs** too: `templates/ko` and `templates/en`.

## How it is written

- Plain, short words, in both languages. An error says what happened and what to do next.
- A guarantee has a test that fails without it. That goes for the engine, approvals, secrets and the sandbox above all.
- A new service is an extension and not a part of the core.
- A new dependency needs a reason in the result.
- Nothing that an agent, a page or a ticket says may approve, choose where a secret goes, or open a file.
