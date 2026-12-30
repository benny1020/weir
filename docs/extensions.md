# Writing extensions

[한국어](extensions.ko.md)

How to connect your ticket system, deployments, messenger or code host. Triggers, steps, notifiers and hosts are all **extensions**: each fills in one method of a small interface. Weir takes care of the settings form, the secrets, not doing things twice, trying again and the records.

An extension is one folder: `extension.yml` says what it is called and which settings it needs, and a program does the work. The bundled `github`, `gitlab` and `http-notify` are made the same way. Read them in [`extensions/`](../extensions).

## Five minutes

Use **Extensions → Make your own** in the app, or a terminal:

```bash
weir ext new tickets --kind trigger --lang js
```

You get an example that already works:

```
tickets/
  extension.yml                name, version, settings, permissions
  main.mjs                     what it does. This is the file to change
  fixtures/item.example.json   example input, and what should come out
  weir.mjs, weir.d.mts         does the talking, with types (no packages to install)
  README.md, CLAUDE.md         a guide for people and for AI tools
```

If you made it in the app, it is checked there on every save. In a terminal:

```bash
weir ext check tickets
```

```bash
weir ext install tickets
```

While in development it works in **test runs**. One that you made in the app is linked already. For a folder that you made in a terminal, choose **Follow for development** under **Install from a folder** on the **Extensions** page. A deployed pipeline only uses installed versions. An installed version is never edited: raise `version` and install again.

**An AI tool can write it.** Open Claude Code or Codex in the new folder and say "here is the API of our ticket system, start work when a ticket becomes ready". It reads the guide and the types in there, and checks its own work.

## The interfaces

| To make | Fill in | When it is called | `--kind` |
| --- | --- | --- | --- |
| **Trigger** | `poll(call)` | Every few minutes. It emits what to start on | `trigger` |
| **Step** | `run(call)` | When it is its turn. It returns `output` | `step` |
| **Notifier** | `notify(call)` | When someone has to decide, or a run has ended | `notifier` |
| **Host** | `pr(call)`, `checks(call)`, `merge(call)` | To open a pull request, wait for its checks and merge it | `host` |
| **Runner** | `run(call)` | To run agents another way (experimental) | `runner` |

Every method gets one `call`.

| In `call` | |
| --- | --- |
| `config` | The settings of this step or trigger in the pipeline |
| `settings` | What is filled in once for the whole extension, such as the address of the service |
| `secrets` | The values of the secrets under `permissions.secrets` |
| `dry_run` | `true` in a test run. Change nothing outside then |
| `log(text)` | A line that people see while it works |
| `context` | `run_id`, `step_id`, `attempt`, `idempotency_key`, `waited` (seconds since the first call) |
| Triggers only | `emit({ id, data })`, `cursor` |
| Steps only | `run` (the work), `report` (what happened so far, the text of a pull request) |
| Notifiers only | `event` (`kind`, `title`, `pipeline`, `run_id`, `error`) |

In JavaScript an editor checks the types, because `main.mjs` begins with `// @ts-check`. All of them are in `weir.d.mts` in the folder. In Python you derive from classes with the same names (`Trigger`, `Step`, `Host`, …). Any other language exchanges [lines of JSON](#any-other-language).

## Example: a ticket system

This extension starts work when a ticket becomes ready, and leaves the address of the pull request on the ticket. The tests of this repository run the code on this page.

### 1. Say what has to be filled in

```yaml extension.yml
api: 1
name: tickets
version: 1.0.0
title: Our tickets
description: Starts when a ticket reaches a status, and leaves the result on it
run: [node, main.mjs]

settings:                          # filled in once for the whole extension
  url: { type: string, title: Address of the ticket system, required: true }
  TICKET_TOKEN: { type: secret, title: Token, help: Made on your profile page under API tokens }

triggers:
  - id: ticket
    title: Ticket
    description: When a ticket reaches a status
    mode: poll
    every: 5m                      # at least 10s
    config:                        # filled in for each pipeline. The settings form comes from here
      project: { type: string, title: Project, required: true }
      status:  { type: string, title: When it becomes, default: ready }
    output:                        # pipelines read ${{ event.key }}
      key:   { type: string }
      title: { type: string }
      body:  { type: text }

steps:
  - id: comment
    title: Comment on a ticket
    description: Leaves a text on a ticket, such as the address of the pull request
    changes_outside: true          # always, when it sends, writes or deletes something elsewhere
    config:
      ticket: { type: string, title: Ticket, required: true }
      text:   { type: text, title: Text, required: true }
    output:
      url: { type: string }

permissions:
  network: ["${{ settings.url }}"] # shown to whoever installs it
  secrets: [TICKET_TOKEN]          # only these are handed over
  commands: []                     # commands it runs on this computer
```

### 2. Fill in the methods

```js main.mjs
// @ts-check
import { http, start } from "./weir.mjs";

/** How to ask the service is written in one place. */
const ask = ({ settings, secrets }, path, options = {}) =>
  http(`${settings.url}/api${path}`, { ...options, headers: { authorization: `Bearer ${secrets.TICKET_TOKEN}` } });

/** @type {import("./weir.mjs").Trigger} */
const ticket = {
  async poll(call) {
    const { project, status } = call.config;
    const found = await ask(call, `/tickets?project=${encodeURIComponent(project)}&status=${encodeURIComponent(status)}`);
    call.log(`Found ${found.length}`);
    // Emit everything there is. One id starts one run, once, so there is no need to remember what was handled.
    for (const t of found) call.emit({ id: `${t.key}:${status}`, data: { key: t.key, title: t.title, body: t.body } });
  },
};

/** @type {import("./weir.mjs").Step} */
const comment = {
  async run(call) {
    const { ticket, text } = call.config;
    if (call.dry_run) return { output: { url: "" } }; // a test run changes nothing outside
    const made = await ask(call, `/tickets/${encodeURIComponent(ticket)}/comments`, { json: { text } });
    return { output: { url: made.url } }; // ${{ steps.<id>.output.url }} in later steps
  },
};

start({ triggers: { ticket }, steps: { comment } });
```

### 3. Check it with examples

Examples are `fixtures/<id>.<name>.json`. Delete the `fixtures/item.example.json` that came with the folder. Write the answers of the service under `http`, and the real code runs to its end without a network.

```json fixtures/ticket.example.json
{
  "params": {
    "settings": { "url": "https://tickets.example.com" },
    "config": { "project": "ORDER" }
  },
  "http": {
    "GET /api/tickets?project=ORDER": [{ "key": "ORDER-142", "title": "Refunds", "body": "Refund a part of an order" }]
  },
  "emits": [{ "id": "ORDER-142:ready", "data": { "key": "ORDER-142" } }]
}
```

```json fixtures/comment.example.json
{
  "params": {
    "settings": { "url": "https://tickets.example.com" },
    "config": { "ticket": "ORDER-142", "text": "There is a pull request" }
  },
  "http": { "POST /api/tickets/ORDER-142/comments": { "url": "https://tickets.example.com/ORDER-142#1" } },
  "expect": { "output": { "url": "https://tickets.example.com/ORDER-142#1" } }
}
```

```json fixtures/ticket.refused.json
{
  "params": { "settings": { "url": "https://tickets.example.com" }, "config": { "project": "ORDER" } },
  "http": { "GET /api/tickets": { "status": 401, "body": { "message": "unknown token" } } },
  "error": "answered 401"
}
```

What should come out is `expect` (the result), `emits` (a number of events, or the events), `wait` (a text in the reason) or `error` (a text in the error). In `expect` and `emits` you only write the values you care about. An extension that runs other programs can have their answers as well: `"commands": { "git ls-remote": "" }`.

### 4. Use it in a pipeline

Fill in the address and the token once under **Extensions → Our tickets**. The token goes into the keychain. Then pick it on the map, or write:

```yaml
triggers:
  - use: tickets/ticket@1
    with: { project: ORDER }
    inputs: { title: "${{ event.title }}", request: "${{ event.body }}" }
steps:
  # …
  - id: tell
    use: tickets/comment@1
    with: { ticket: "${{ event.key }}", text: "Pull request: ${{ steps.pr.output.url }}" }
```

## When you write a trigger

- **The `id` is everything.** One `id` starts one run, once. To start again when a ticket comes back to the same status, put the status or a time into it. With something that changes at every touch, such as the time of the last edit, a comment is enough to start another run.
- When a trigger is switched on, whatever already exists is noted as seen and does not start anything. `start_from: existing` in the pipeline changes that.
- Turn all the pages of a list. With the first one alone, an old ticket that moves up later looks like new work. One call may emit 1000 events.
- When there is too much to look at each time, `return { cursor }`. It comes back as `call.cursor` the next time.
- The pipeline says which repository the work is for, not the event. If one ticket system holds the work of several repositories, make a pipeline for each and tell them apart in the `config` of the trigger, by project or label.
- After three failures in a row people are told once, and the list of pipelines shows why. If a token has expired, throw an error that says so.
- Text from outside reaches agents marked as **material**, not as instructions.

## When you write a step

- Write **`changes_outside: true`** when it changes something elsewhere. Weir then never repeats it on its own, asks a person whether it happened if the app was closed halfway, and lets the approval before it be taken back for 60 seconds.
- `context.idempotency_key` is the same when the same thing is asked for again. Hand it on if the other side can use it.
- Not ready yet? `return new Wait(60, "waiting for the checks")` calls it again in 60 seconds (from 5 seconds to a day), also after a restart. When somebody has to do something elsewhere, such as a review, write `new Wait(300, "waiting for a review", { person: true })`: people are told once. They are also told when it has waited for more than two hours.
- A step has ten minutes to answer. If it needs longer, put `minutes: 30` into its entry in `extension.yml`. A trigger has two minutes, a notifier 30 seconds.
- `throw retry("…")` for passing trouble: three more tries, further and further apart. Any other error fails the step, and its text goes to the screen and to the agent as it is. Say **what helps**.
- `run` has `title`, `request` and `event`, and with a repository `dir` (the checkout), `branch`, `base`, `sha` and `approved` (the commit a person approved last).

## A code host

A pipeline only says `host/pr@1`, `host/checks@1` and `host/merge@1`. The extension for the place that the repository is at does the work. GitHub and GitLab come with Weir. For another one, fill in three methods, and the same pipelines work there: `start({ host: { pr, checks, merge } })`.

```bash
weir ext new our-git --kind host --lang js
```

- `extension.yml` says `provides: [host]`. The check tells you about steps, settings and outputs that are missing.
- **`pr`** pushes the branch with `push(run)` and opens a pull request, or updates the one that is there. It returns `number` and `url`.
- **`checks`** returns a `Wait` until everything has passed, and then `passed`. When something failed, `throw` what and why: the step that wrote the code gets it, as material and not as an instruction.
- **`merge`** merges `run.approved ?? run.sha` and no other commit, with the pull request into `run.base`. It has to refuse when there are commits that nobody approved, also when somebody else has merged those already.
- When a run changes several repositories, it is called once for each that has changed. `run.dir`, `run.base`, `run.sha` and `run.approved` are those of that repository. What is done is not asked for again, but the app may have been closed in the middle, so `pr` and `merge` have to bear being called twice.
- A repository is matched by the address of its `origin`: the server in `settings.url`, or one that has the name of the extension as a part, like `gitlab` in `gitlab.example.com`. When two fit, a person chooses on the page of the repository.

The one definition is [`host.yml`](../crates/weir-core/src/host.yml).

## The toolbox

In `weir.mjs`, and with the same names in `weir.py`. Only `throw retry(text)` is `raise Retry(text)` there.

| | |
| --- | --- |
| `http(url, { json, method, headers })` | Asks and answers in JSON. Turns errors into readable text with an `error.status`, and never follows on to another server, where a token could leak |
| `command("git", ["log"], { cwd })` | Runs a program without a shell, so that a title cannot become a command |
| `push(run)` | Pushes the branch of this run, and only that one |
| `ending(log)` | The end of a log without colours and hidden signs, to put into an error |
| `new Wait(seconds, reason)` · `retry(text)` | Call again later · an error worth another try |

## Proxies and certificates

- **Certificates.** Those in the keychain of this Mac are trusted. That needs Node 24.6. With an older one, set `NODE_EXTRA_CA_CERTS` in your shell profile.
- **Proxies.** `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY` from your shell profile are passed on to extensions and agents. Node's `fetch` only uses them with `NODE_USE_ENV_PROXY=1`, so write `run: [env, NODE_USE_ENV_PROXY=1, node, main.mjs]` if you need it.
- **`http://` addresses.** A token would travel where it can be read, so they are refused. The exception is `url` in the settings of the extension, once a person has said on the screen that it is all right.

## The rest of extension.yml

- Setting types: `string`, `text` (several lines), `number`, `boolean`, `list`, `object`, `secret`. `enum` makes a menu.
- A secret gets its title and help under `settings` with `type: secret`, and is listed under `permissions.secrets` too. Its value arrives in `call.secrets`. A `secret` under `config` lets each pipeline pick the **name** of a saved secret, and its value arrives in `call.config`. An extension can have its own secrets and those without an owner.
- `title`, `description` and `help` can be `{ en: …, ko: … }`.
- Pipelines write **name/id@major**, such as `tickets/ticket@1`. Raise the major version when a change breaks them.

## Any other language

Read one line, write a few. The line with the `id` is the last one. Triggers are called `poll:`, steps `run:`, notifiers `notify:` and runners `agent:`.

```
→ {"id":1,"method":"poll:ticket","params":{"config":{…},"settings":{…},"secrets":{…},"cursor":null,"dry_run":false,
     "context":{"run_id":null,"step_id":null,"attempt":1,"idempotency_key":"…"}}}
← {"log":"Found 3"}
← {"emit":{"id":"142","data":{"title":"Refunds"}}}
← {"id":1,"result":{"cursor":"142"}}
```

Instead of `result`: `{"id":1,"error":{"message":"…","retry":true}}` or `{"id":1,"wait":{"seconds":60,"reason":"…"}}`. `{"cancel":1}` arrives when the run is stopped. Lines that are not JSON, and standard error, become log lines. One line holds up to 8 MB. In a check, `http` and `commands` of an example arrive as `params.example`. `api: 1` keeps working when the app is updated.

## What the check looks at

`weir ext check` reads `extension.yml` and looks whether every entry has an example, whether each example gives what it should, whether the same input gives the same `id`s, whether it stops when cancelled, and whether a host has the whole interface.

## Limits worth knowing

- Only the secrets under `permissions.secrets` are handed over, but internet access and commands are **shown, not blocked**. Install what you trust.
- There are no webhooks yet. A laptop cannot be reached from outside, so write a `poll` trigger.
- `runners` are experimental. Their contract may change.
