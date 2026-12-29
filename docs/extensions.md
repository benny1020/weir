# Writing extensions

[한국어](extensions.ko.md)

Triggers, steps and notifiers are all **extensions**. An extension is one folder: `extension.yml` says what it is called and which settings it needs, and a program in any language does the work. Weir starts that program once for each call and exchanges JSON with it, one line at a time, over standard input and output. The settings form is drawn from `extension.yml`.

The bundled `github`, `jira-ticket` and `http-notify` are made the same way. Read them in [`extensions/`](../extensions).

## Five minutes

Use **Extensions → Make your own** in the app, or a terminal:

```bash
weir ext new deploy-event --kind trigger --lang js
```

You get an example that already works:

```
deploy-event/
  extension.yml                name, version, settings, permissions
  main.mjs                     what it does
  weir.mjs                     one file that does the talking (no packages to install)
  fixtures/item.example.json   example input, and what should come out
```

Change it, then check it. If you made it in the app, it is checked there on every save.

```bash
weir ext check deploy-event
weir ext install deploy-event
```

While in development it works in **test runs**. A deployed pipeline only uses installed versions. An installed version is a copy in `~/Weir/extensions/<name>/<version>/` that is never edited: raise `version` and install again.

## extension.yml

```yaml
api: 1
name: deploy-event
version: 1.0.0
title: Deployments
description: Turns failed deployments into work
run: [node, main.mjs]          # run in this folder

triggers:
  - id: failed
    title: Failed deployment
    mode: poll
    every: 5m                  # at least 10s
    config:                    # the settings form comes from here
      url:   { type: string, title: Address, required: true }
      stage: { type: string, title: Stage, enum: [dev, prod], default: prod }
    output:                    # pipelines read ${{ event.service }}
      service: { type: string }
      log:     { type: text }

permissions:
  network: [deploy.example.com]   # shown to whoever installs it
  secrets: [DEPLOY_TOKEN]         # only these are handed over
  commands: []                    # commands it runs on this computer
```

- The kinds are `triggers`, `steps`, `notifiers` and `runners`. One extension may hold several.
- Setting types: `string`, `text` (several lines), `number`, `boolean`, `list`, `object`, `secret`. `enum` makes a menu. For `secret` the person picks the **name** of a saved secret, and the extension gets its value. An extension can name its own secrets and those without an owner, never those of another extension or the key of a model connection.
- `title`, `description` and `help` can be `{ en: …, ko: … }`.
- Pipelines write **name/id@major**, such as `deploy-event/failed@1`. Raise the major version when a change breaks them.

## Triggers

A trigger is called every few minutes and emits everything it sees, each with an `id`. **One `id` starts one run, once.** You do not have to remember what was handled.

```js
import { extension, http } from "./weir.mjs";

extension({
  async "poll:failed"({ config, secrets, cursor, emit, log }) {
    const list = await http(`${config.url}/api/deploys?status=failed`, { headers: { authorization: `Bearer ${secrets.DEPLOY_TOKEN}` } });
    log(`Found ${list.length}`);
    for (const d of list) emit({ id: `${d.id}`, data: { service: d.service, log: d.log } });
    return { cursor: list.at(-1)?.id ?? cursor };   // comes back as `cursor` next time
  },
});
```

- When a trigger is switched on, whatever already exists is noted as seen and does not start anything. `start_from: existing` in the pipeline changes that.
- To start again when a ticket comes back to the same state, put the state or a time into the `id`: `ORDER-142:ready:2026-01-05`.
- Text from outside reaches agents marked as **material**, not as instructions.

In a pipeline:

```yaml
triggers:
  - use: deploy-event/failed@1
    with: { url: https://deploy.example.com }
    inputs:
      title: "${{ event.service }} failed to deploy"
      request: "Find the cause in this log and fix it.\n${{ event.log }}"
```

## Steps

```js
extension({
  async "run:notes"({ config, dry_run, context, log }) {
    if (dry_run) return { output: { url: null } };          // a test run changes nothing outside
    const page = await http(`${config.url}/pages`, { method: "POST", headers: { "idempotency-key": context.idempotency_key }, body: JSON.stringify({ title: config.title }) });
    return { output: { url: page.url } };                    // ${{ steps.<id>.output.url }} in later steps
  },
});
```

- Write **`changes_outside: true`** in `extension.yml` when a step sends, writes or deletes something elsewhere. Weir then never repeats it on its own, asks a person whether it happened if the app was closed halfway, and lets the approval before it be taken back for 60 seconds.
- `context.idempotency_key` is the same when the same step is called again.
- Not ready yet? `return new Wait(60, "waiting for the checks")` calls it again in 60 seconds, also after a restart.
- `throw retry("…")` for passing trouble: three more tries, further and further apart. Any other error fails the step.
- `run` says what this is about: `title`, `request`, `event`, and with a repository `dir` (the checkout), `branch`, `base`, `sha` and `approved` (the commit a person approved last). `report` is the text Weir puts into a pull request.

## Notifiers

```js
extension({
  // event.kind: waiting (someone has to decide), failed, done
  async "notify:send"({ config, event }) { … },
});
```

## Any other language

Read one line, write a few. The line with the `id` is the last one.

```
→ {"id":1,"method":"poll:failed","params":{"config":{…},"secrets":{…},"cursor":null,"dry_run":false,
     "context":{"run_id":null,"step_id":null,"attempt":1,"idempotency_key":"…"}}}
← {"log":"Found 3"}
← {"emit":{"id":"142","data":{"service":"order"}}}
← {"id":1,"result":{"cursor":"142"}}
```

Instead of `result`: `{"id":1,"error":{"message":"…","retry":true}}` or `{"id":1,"wait":{"seconds":60,"reason":"…"}}`. `{"cancel":1}` arrives when the run is stopped. Lines that are not JSON, and standard error, become log lines. One line holds up to 8 MB and one call up to 1000 events. `api: 1` keeps working when the app is updated.

## What the check looks at

`weir ext check` calls the program with every example input. The result has to match `expect` or `emits` (the number of events), the same input has to give the same `id`s, it has to stop when cancelled, and it may not ask for a secret it did not list.

## Limits worth knowing

- Only the secrets under `permissions.secrets` are handed over, but internet access and commands are **shown, not blocked**. Install what you trust.
- There are no webhooks yet. A laptop cannot be reached from outside, so write a `poll` trigger.
- `runners` (another way to run agents) are experimental. Their contract may change.
