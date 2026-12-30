# How it is built

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/en/overview-dark.svg" />
  <img src="images/en/overview-light.svg" alt="A request goes from step to step, and agents run on your Mac in a checkout made for the run." width="960" />
</picture>

```
crates/weir-core/     files, checks, engine, records, extensions, agent runners, approvals
crates/weir-cli/      the weir command, and weir serve
apps/desktop/         the window (React) and the Mac app around it (Tauri)
extensions/           github, gitlab, http-notify
templates/            what a new team starts with, in Korean and English, and the guide for AI tools
scripts/tools/        the real Claude Code and Codex against stand-in models, a stand-in GitHub and a stand-in GitLab
```

The window talks to the core through one function, `call(method, params)`, and one stream of events. In the app those are Tauri commands. In `weir serve` they are HTTP on this computer. So the whole window can be tested in an ordinary browser, and the core never knows which one it is talking to.

## Files are the settings, SQLite is the record

Pipelines, agents, rules and standards are files in `~/Weir`. A version of an agent that was used is never edited. Pressing **Deploy** resolves all of it into one snapshot, and a run reads nothing else, except for which way its agents get to their model. An agent that edits a rule halfway through changes nothing about its own run.

Runs, results, approvals, messages and logs are in SQLite, in the app's data folder.

## The engine

`engine.rs` is one loop. Read where the run stands, do the next step, then **save its result and move on in the same transaction**. Memory can be lost at any time.

- After a crash, a step that was running starts again from the commit it began with. A step that changes something outside is marked *unclear* and goes to a person instead. The same holds when a pause cuts it off.
- The process groups of children are recorded with their start time. The next start ends what is left of them before it does anything else.
- One event starts one run: the event and the run are saved together, under a unique key.
- Going back marks later results as stale. They stay readable and no longer count. Steps that were left out because the change looked small, and caught up after it had grown, go with the step they looked at.
- One process moves runs, whichever holds `engine.lock`. Others can only add to the queue.

### When a step says no

- `on_fail.back_to` names the step that does its work again. It gets the whole task, what it handed in, and what was found. The steps in between run again, approvals too.
- A review that looks again gets what it said the last time (`prompt::SENT_BACK`), or every round would start from nothing.
- An agent that breaks down has not said no. Only its own step is tried again.
- A person who sends the work back does not repeat the findings. `go_back` takes them from the open request.
- Before code is written again, `keep_up` looks whether the newest base branch still goes together with it. If not, both are merged with the marks of the conflict in the files, and the harness does not let the agent finish while one is left.
- A run whose work is in the base branch already, however it got there, starts its branch again from the newest base (`merged`, `renew`). Its own branch would conflict with its own changes after a squash.

Why not an existing workflow engine? They bring a server to run next to the app, or replay code that has to be deterministic, and neither fits a list of steps on one laptop. The price is that these guarantees are ours to prove, so `crates/weir-cli/tests/crash.rs` kills the real process again and again.

### Runs in several repositories

A run is about one repository, and others can go along with it: `Snapshot.along`, chosen where the work starts. `work.rs` knows all of its checkouts, and is the only file that knows how they are written down. The rest of the engine asks `Work` for the head, the change or a way back, and gets one answer for all of them.

- The checkouts lie side by side in `<run>-repos`, under the names that the folders have on the computer. Programs start in the first one. A path of another one is `../common/src/x`, for agents, rules and the window alike.
- Where the code stands is one text: the commit of the first, then a line `<commit> ../common` for each of the others. So a comparison of two of them, such as at an approval, holds for all. With one repository it is just a commit.
- `several.rs` has what is done in each: commands that read `repository.…`, and the steps of a code host. They go in the order of merging, the first repository last. What is done is saved after each one (`State.parts`).
- The checks of the first repository may need what the others bring. While that is not merged, a failure sends nobody back. It is shown at the approval, and looked at again before the merge.
- What a run gets hold of only because of the others (`Core::brought`) has to have been seen before it starts.

One artificial Git repository around all of them would have been less work. But tools that ask Git, such as `git describe`, would then see something else than on the computer of the person or in CI.

### Runs side by side

| What a run has to itself | Where |
| --- | --- |
| Checkout | `<run>` (`<run>-repos` with one for each when there are several) in the folder for checkouts (`trees` in `weir.yml`, or else `~/.weir/trees`, because many build tools stumble over the space in `Application Support`), a Git worktree. The folder of the person is only read |
| Branch | `weir/<run>-<title>-<mark>`. Runs are counted on every computer, so the mark tells run 12 of two people apart on the same server |
| Temporary folder | `TMPDIR`, one for each run. The sandbox closes those of the others |
| Results, conversations, logs, cost | Rows with the number of the run |

- Making a checkout and fetching wait for each other within one repository. Runs that begin together share one `git fetch`, so none of them starts from an old state (`git::fetch`).
- `max_runs` says how many go on at the same time. The next one comes from the pipeline with the least going on. A run that waits for a person, a timer or CI takes no place. `max_agents` is a second limit, for all runs together. Both can be changed while runs go on.
- What takes long, such as the checkout of a large repository, is done apart from the threads that answer the window (`heavy`). A checkout that is no longer needed is moved out of the way first and deleted afterwards.

## Agents

`sandbox.rs` says once what a run may read and write (`Walls`), and says it three ways: as rules for `sandbox-exec`, which Weir puts around tests and harness checks, as settings for Claude Code, and as a permission profile for Codex. The home folder is closed. `TOOLS` lists what builds start from, `ASKED` the settings with passwords that a person is asked about, `PRIVATE` what no setting opens. The last two stay closed whatever is open around them, so a tool whose folder holds a sign-in can be opened without it.

`runner/` starts Claude Code or Codex for each call and reads their event streams. Both implement one small interface, `Cli`: what to start, what a line of output means, and what came of it. Starting, reading, stopping and time limits are written once, in `runner/cli.rs`. One more tool is a type with `Cli`, a line in `tools::TOOLS` and a line in `runner::run`, or an extension without touching the core.

`access.rs` decides how an agent reaches its model. A runner only knows the interface `Access`, which gives it the name of a model and, if there is one, an endpoint. Two types implement it:

| | |
| --- | --- |
| `AppLogin` | The account Claude Code or Codex is signed in to. There is no endpoint, and Weir never sees the token |
| `ApiKey` | A key from the keychain, for the provider's API or an address of your own, with other model names and a monthly limit |

`access::of` is the only place that picks one: what the agent says, then what `access` in `weir.yml` says for its tool, then the sign-in. It is asked each time an agent starts and is not part of the snapshot, so that a run that waits because of a limit or a key goes on with what a person has changed. A vault would be a third type and one more line there. A cloud provider that wants its requests signed also needs a kind of endpoint of its own, and a line in each runner that can use it.

Every agent hands in the same shape: `title`, `conclusion`, `body`, `decisions`, `risks`, `checks`, `files`, `questions`, `findings`, `verdict`. The window is built from those fields and never from guesses about text.

`guides.rs` reads what the repository itself tells agents: `CLAUDE.md` and `AGENTS.md` on the base commit, with the files they bring in. Neither tool reads them on its own here, or a change could rewrite its own rules.

`agents.rs` puts the instructions together in layers (Weir, team, repository, pipeline, agent, step), lets the agent work, and then checks the harness: paths, tests, size, secrets, required parts, commands. What fails goes back into the same conversation, up to `max_rounds` times.

The core commits. Agents cannot write to `.git`.

## Approvals

`people.rs` holds everything a person decides. An approval stores the versions and the commit that were shown, and refuses to go through when either has moved.

## Conversations

`talk.rs` lets people talk with any agent that has worked on a run, whatever became of the run. A conversation belongs to one agent in one step.

- It resumes the agent's own session. When the command line tool has forgotten that session, the agent is told everything again from the database.
- It only reads, with none of the agent's own tools or MCP servers. The checkout of a finished run is put back in the same place on a detached head, because Claude Code finds a session by its folder, and is taken away ten minutes after the last answer. No branch is made or moved.
- It can only propose. Beside an open approval, a proposal makes a new version of the document and the steps in between run again. Anywhere else it goes back to the step (`Redo::OnTop`): the code stays, and the agent goes on in the same session. A person presses the button either way.
- Only the agent of the document on screen holds up an approval while it answers.
- Its cost is kept with its messages and not with the run, so that asking about a run does not change its history.

The window gets the answer as the events of [AG-UI](https://docs.ag-ui.com/concepts/events), wrapped as `{"type": "talk", "run", "message", "event"}`: `RUN_STARTED`, `TEXT_MESSAGE_*`, `REASONING_MESSAGE_CHUNK`, `TOOL_CALL_*`, then `RUN_FINISHED` or `RUN_ERROR`. A proposal is an `interrupt` outcome with the reason `weir:change`. `metadata.at` says where a piece belongs, so a window that opens in the middle or hears something twice still ends up with the right text. `apps/desktop/src/lib/agui.ts` adds the events up. Two things differ from plain AG-UI: the arguments of a tool are one line to show, `{"text": …}`, and an answer that starts over sends its text again from `at: 0`. Claude Code writes its answer word by word. Codex hands it over in one piece, so there the text appears at once.

## Extensions

`ext.rs` starts a program for each call and speaks JSON lines with it. [Writing extensions](extensions.md) is the whole contract. The bundled ones have no private way in. The kit in `templates/scaffold/` turns the lines into interfaces (`Trigger`, `Step`, `Notifier`, `Runner`, `Host`), and every extension carries a copy of it.

What a person fills in for a whole extension is in `weir.yml`. It is read when the extension is called and is not part of a snapshot, and an imported pipeline cannot bring it along.

## Code hosts

A pipeline says `host/pr@1`. `host.yml` is that interface, written like the manifest of an extension, and an extension with `provides: [host]` is compared with it. `host::of` finds the one for a repository: what the repository says, then the address in the settings of an extension, then the name of the server. When a run begins, `Workspace::at_host` puts the extension into its snapshot, in the version that was deployed. So a run never changes its host, and one pipeline works for repositories on several.

## The map

Where each step of a run stands is decided once, in `apps/desktop/src/lib/standing.ts`. The bar, the map and the list of runs all go by it.

`apps/desktop/src/lib/map.ts` is a pure function from steps to positions and lines. The editor, a run, the templates and the exported picture all draw what it returns. A long pipeline is folded into lines, and of all the ways to fold it the window takes the one it can draw largest.

## Speed

Measured on an Apple M-series laptop with two thousand finished runs in the record (414 MB): the core is ready in under 10 ms, uses about 20 MB, and answers every call of the window in under 10 ms. At rest it uses about 0.05% of one core. With the processor slowed down four times, no page of the window keeps it busy for more than 140 ms, and a map of 14 steps is laid out in about 0.013 ms. What is asked again and again, such as the deployed pipelines twice a second, is read once and kept.

## Working on it

`./scripts/check.sh` runs everything CI does in about a minute. `node e2e/pictures.mjs` in `apps/desktop` films the README's pictures again.
