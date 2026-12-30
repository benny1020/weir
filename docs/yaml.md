# The files

[한국어](yaml.ko.md)

Everything you set up is a file in `~/Weir`. The app reads and writes the same files, and keeps your comments and spacing. An unknown key is an error with a line number, never a setting that silently does nothing. Check a file without the app: `weir check` (all of the folder) or `weir check pipeline.yml`.

```
~/Weir/
  AGENTS.md, CLAUDE.md          a guide that Claude Code and Codex read. Weir writes it
  weir.yml                      name, language, model connections (without keys) and which one is used, team rules,
                                settings of extensions
  pipelines/shop.yml            one file for each pipeline
  agents/architect/1.yml        one file for each version. A version that was used never changes
  standards/development/1.yml   what every repository has to keep to
  repositories/shop.yml         path, base branch, commands, protected paths, code host
  rules/code-style.md           documents that agents read
  extensions/github/1.0.0/      installed extensions
```

Editing a file does not change a running pipeline. **Deploy** takes a snapshot of the pipeline, its agents, rules and extension versions, and runs only use that.

## A pipeline

```yaml
version: 1
name: Development
description: What it is for
extends: development@1             # a team standard to build on
repository: shop                   # any: picked at the start. Leave out for work without code
instructions: Told to every agent here
context: [rules/code-style.md]
limits: { cost_usd: 30 }           # stops and asks when a run reaches it. What Codex costs is not known
triggers:
  - use: core/manual
  - use: core/schedule
    with: { cron: "0 9 * * 1-5" }
  - use: github/issue@1            # extension/id@major version, also for one of your own
    with: { repo: owner/name, label: weir }
    inputs: { title: "${{ event.title }}", request: "${{ event.body }}" }
    start_from: now                # existing also starts what is already there
notify:
  - use: core/desktop
  - use: http-notify/post@1
    with: { url: SLACK_WEBHOOK }   # the name of a saved secret
    on: [waiting, failed]          # waiting, failed, done. All of them if left out
steps: []
```

## Steps

Keys that every step has:

| Key | Meaning |
| --- | --- |
| `id`, `name`, `group` | `id` is how others refer to it. Steps with the same `group` stand together on the map |
| `use` | `core/agent`, `core/approval`, `core/command`, `core/http`, `core/ask`, `core/wait`, or `extension/id@1` |
| `when` | Left out unless this is true, such as `${{ !change.small }}` |
| `on_fail` | `{ back_to: design, max: 2, then: ask }`. Goes back up to `max` times, then asks a person or stops (`then: stop`) |
| `mode: observe` | Writes down a failure but blocks nothing. Good for trying out a new check |
| `limits` | `{ minutes: 20, cost_usd: 5 }` |
| `lock`, `after` | For team standards, below |

**core/agent**

```yaml
- id: review
  use: core/agent
  agents:
    - architect@1
    - use: security-reviewer@2
      add:                         # for this step only
        instructions: Look at payments first
        context: [docs/payment.md]
        effort: xhigh
        harness: { require: [risks] }   # can only be stricter
  run: parallel                    # or sequence
  pass: all                        # or any: one of them is enough
  instructions: What to do in this step
  input: ["${{ steps.impact.output }}"]   # all earlier results if left out
  writes: code                     # may change the checkout. Reads only if left out
  save_as: docs/plans/${{ run.id }}.md    # keep the result as a file in the repository
```

In a step that can send work back (`on_fail.back_to`), or that has `pass`, every agent has to say `pass` or `fail`. One that does not is asked again in the same conversation, and when it still does not, the step fails. For a reviewer in any other step, `require: [verdict]` in its harness does the same.

**core/approval**

```yaml
- id: approve
  use: core/approval
  show: [design, review]           # results to put in front of the person
  chat_with: design                # whose agent answers in the chat
  seats: risk                      # 1 (default), 0, or risk: only when the change is risky
  due: 1d                          # shown, and reminded of an hour before
  undo_window: 60                  # seconds to take it back. 60 before a step that changes something outside, else 0
```

**The others**

```yaml
- { id: test, use: core/command, with: { run: "${{ repository.commands.test }}", env: { CI: "1" } } }
- { id: hook, use: core/http, with: { url: https://example.com/x, method: POST, body: { id: "${{ run.id }}" } } }
- { id: which, use: core/ask, with: { question: Which region?, options: [EU, US] } }
- { id: later, use: core/wait, with: { for: 30m } }
```

When a command needs a secret, such as the password for a private registry, name it under `secrets`.

```yaml
- id: test
  use: core/command
  with:
    run: ./gradlew test
    secrets: { REGISTRY_PASSWORD: registry }     # variable: name of a saved secret
```

Only that command gets it, as a variable, and it is hidden in logs and results. Where it goes is shown when you deploy. **The command also runs tests that an agent has written, and those can read it.** Use an account that can only read, and give it only to the step that needs it.

`run` is a command for the shell. Values from a run reach it as variables through `env`, never pasted into the command, so text from outside cannot become a command.

```yaml
- id: authenticated
  use: core/http
  with:
    url: https://example.com/x
    secrets:
      X-API-Key: api_key
```

In `with.secrets`, use the header name (`X-API-Key`) as the key and the name of a saved secret (`api_key`) as the value. If `core/http` sends any secrets in headers, it does not follow redirects. The address then has to start with `https://`, with its host written out and not made from a value.

A pull request is made by the same steps on every code host.

```yaml
- { id: pr, use: host/pr@1, when: "${{ repository.host }}", with: { draft: true } }
- { id: checks, use: host/checks@1, when: "${{ repository.host }}", on_fail: { back_to: build, max: 2 } }
- { id: merge, use: host/merge@1, when: "${{ repository.host }}", with: { method: squash } }   # squash, merge
```

The address of `origin` says whether the extension `github` or `gitlab` does the work. When it does not, write `host: gitlab` in the repository, or `none` for no host at all. With the `when`, a repository without a host leaves these steps out.

A name such as `github/token` belongs to the extension `github`, and nothing else can use it. The keys of model connections cannot be used here at all. The first time a pipeline sends a secret somewhere, a person has to agree when it is deployed.

### With several repositories

Somebody can add repositories to change with it when the work starts. The same pipeline then runs like this, and there is nothing to write in the YAML.

| Step | Where |
| --- | --- |
| `core/agent` | Sees all of them. A file of the repository that the work is about is `src/x`, one of another is `../common/src/x` |
| A command that reads `repository.` (`${{ repository.commands.test }}`) | Once in each repository with its own values, in the order of merging. The same goes for `before` and `checks` of a harness |
| A command written out (`npm test`) | Only in the repository that the work is about |
| `host/pr`, `host/checks`, `host/merge` | For each repository that has changed. The output is that of the repository that the work is about, and `output.all` has all of them |
| `save_as` | In the repository that the work is about |

`allow_paths`, `deny_paths` and `protected` are matched inside each repository. `repository.*` and `run.sha` below are those of the repository that the work is about, and `change.*` counts all of them. When two or more change together, `change.small` is always false and the risk is never `low`.

## Values

`${{ }}` holds paths, texts, numbers, `== != < > <= >= && || !` and `contains(a, b)`. It cannot call code or read files.

| Path | What it is |
| --- | --- |
| `steps.<id>.output` | A result: `title`, `conclusion`, `body`, `files`, `risks`, … or what an extension gave |
| `event.*` | What the trigger sent. Marked as material when it reaches an agent |
| `run.id`, `run.title`, `run.branch`, `run.triggered` | This run |
| `change.small` | Three files or fewer (`small_files` in `weir.yml`), 200 lines or fewer, no protected path, no file whose lines cannot be counted, started by hand |
| `change.risk` | `low`, `medium` or `high`. However few files there are, it is not `low` when one of them brings in code of others or says how to build (`package.json`, lock files, `build.gradle`, `Dockerfile` and the like), when a script that a command calls is changed, or when lines are taken out of a test that was there. It goes by size and the names of files, and does not read what is in them. With `seats: risk`, work that a trigger started always gets a person |
| `change.files`, `change.lines`, `change.protected` | From the investigator's list at first, and from the real diff once code is written |
| `repository.commands.*`, `repository.host` | The commands of the repository, and the extension for its code host (empty without one) |

A name that does not exist, such as `repository.hots`, is an error before you deploy: it would read as nothing, and `when` would leave the step out without a word.

If steps were left out because a change looked small and the real change turns out bigger, Weir runs those steps before it goes on. When a check fails after that and the work goes back on its own, an approval of the plan that was given is not asked for again. When a person sends it back, it is.

A pipeline with `repository: any` can only be started by hand, because a schedule or a ticket cannot say which repository it is about.

## Agents

```yaml
name: Developer
runner: claude-code                # claude-code, codex, or a runner extension
model: claude-opus-5-6
effort: high                       # low, medium, high, xhigh, max
connection: llm-gateway        # from weir.yml, or login for the app's sign-in. Left out: as access in weir.yml says
instructions: |
  Build the plan as approved.
context:
  - rules/code-style.md
  - { name: Glossary, text: An order is never called a purchase }
  - { name: API, url: https://example.com/openapi.json }
tools: [WebSearch]                 # more Claude Code tools
mcp:
  jira: { command: node, args: [/path/to/your/jira-mcp.mjs], allow: [get_issue], secrets: { JIRA_TOKEN: JIRA_TOKEN } }
limits: { minutes: 30, cost_usd: 5 }
harness:
  before: [npm ci]                 # run first. The agent gets the output
  checks:                          # have to pass before it may finish
    - { name: Lint, run: "${{ repository.commands.lint }}" }
    - ./scripts/check.sh           # can read WEIR_RESULT and WEIR_CHANGED
  max_rounds: 3                    # how often a failure goes back to the agent. 2 if left out
  allow_paths: ["src/**", "test/**"]
  deny_paths: [".github/**"]       # changes there are undone
  max_files: 20
  max_lines: 800
  network: false                   # internet for the commands it runs. The checks that Weir runs always have it
  require: [risks, checks]         # may not be empty in what it hands in
```

Always on, whatever the file says: existing tests cannot be deleted, keys and tokens cannot end up in the change, and nothing outside the checkout can be written.

The way to a model is in `weir.yml`. Keys are not written here. The app puts them into the keychain.

```yaml
connections:
  - { id: llm-gateway, name: LLM gateway, provider: claude, base_url: https://llm.example.com/anthropic, monthly_usd: 200 }
access: { claude: llm-gateway }  # every agent on Claude Code. Left out: the app's sign-in. For OpenAI: openai
```

## Repositories and settings of extensions

```yaml
# repositories/shop.yml
name: shop
path: ~/work/shop
base: main
commands: { test: npm ci && npm test }   # only test is needed. lint, build and install are used when they are there
protected: ["src/payment/**"]
readable: [~/.npmrc]                     # more of your home folder that may be read. The rest is closed
writable: [~/.testcontainers]            # may be read and written
instructions: No business rules in controllers
context: [docs/architecture.md]          # always read. CLAUDE.md and AGENTS.md are read without being listed
host: gitlab                             # left out: found by the address of origin
```

Agents read the `CLAUDE.md` and `AGENTS.md` of a repository from its base branch. Files that they bring in, as with `@docs/style.md`, are read too, and those of a folder when something in that folder is changed.

```yaml
# weir.yml
extensions:
  gitlab: { url: https://gitlab.example.com }   # filled in on the page of the extension. The token is in the keychain
trees: ~/weir-work                              # where the checkouts of runs are made. Left out: ~/.weir/trees. A path without a space is best
max_runs: 4                                     # runs at the same time
max_agents: 4                                   # agents at the same time
```

Commands get a temporary folder of their own run in `TMPDIR`, and its number in `WEIR_RUN`. Use that when your tests open a port: `PORT=$((4000 + WEIR_RUN % 1000)) npm test`.

## Team standards

A standard is a pipeline that others build on with `extends`. In your pipeline, use the same `id` to add settings to one of its steps, or `after: <id>` to put in a step of your own.

A step with `lock: true` cannot be removed, moved, set to `observe`, given a `when`, or left with fewer reviewers or a weaker `pass`. Trying to is an error when you deploy and again when a run starts.
