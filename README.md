<h1 align="center"><img src="docs/images/icon.svg" alt="" width="72" valign="middle" /> Weir</h1>

<p align="center">
  <img src="https://img.shields.io/badge/license-Apache--2.0-2E69F5?style=flat" alt="License: Apache 2.0" />
  <img src="https://img.shields.io/badge/macOS-13%2B-444?style=flat" alt="macOS 13 or later" />
  <img src="https://img.shields.io/badge/Rust%20%2B%20Tauri%20%2B%20React-107569?style=flat" alt="Made with Rust, Tauri and React" />
</p>

<p align="center"><sub><b>English</b> · <a href="README.ko.md">한국어</a></sub></p>

<h2 align="center">Agents do the work. People decide where it matters.</h2>

<p align="center">
  A weir is a low dam that evens out the level of a river. This one does it for a team:<br />
  every change goes through the same steps, whoever asked for it and whichever model wrote it.
</p>

<p align="center">
  <img src="docs/images/en/run.gif" alt="A run on the pipeline map. Agents work from step to step, and the run stops at the approval." width="960" />
</p>

You describe a pipeline: who analyses, who designs, who reviews, what has to pass, and where a person decides. Weir runs it on your own Claude Code or Codex, in a checkout of its own, and stops when it needs you. It is a Mac app. Settings, records and keys stay on your computer. Agents talk to the model you chose, and Weir itself sends nothing anywhere else.

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/en/overview-dark.svg" />
    <img src="docs/images/en/overview-light.svg" alt="Above: a request goes through design, approval of the plan, build, tests, review, pull request and CI, and final approval to the merge. Below: agents run on your Mac, in a checkout made for the run." width="960" />
  </picture>
</p>

- **Agents run on your Mac and not on a server.** When a step begins, Weir starts the Claude Code or Codex that is installed here, as a process. One step can start several at the same time. An agent hands in its result and ends. You can talk to it afterwards, or send it back to change its work, and it goes on in the same conversation.
- **Every run has a checkout of its own**, a copy of the code made as a Git worktree. Agents work in there and nowhere else, and those that review only read. When a run is done, the folder is deleted and the branch stays.
- **What is hard to take back is not left to an agent.** Weir runs the tests, commits, opens the pull request and merges. Approval is a person pressing a button, nothing else.

| Part | What it does | Where |
| --- | --- | --- |
| Engine | The order, going back, approvals, records | [`crates/weir-core`](crates/weir-core) |
| Window | The map, the chat, the button to approve | [`apps/desktop`](apps/desktop) |
| Extensions | Whatever is outside: tickets, GitHub, GitLab, messages | [`extensions`](extensions) |
| Settings | Pipelines, agents and rules. All of them are files | `~/Weir` |

[More about how it is built →](docs/architecture.md)

## What it does

<table>
<tr>
<td width="42%" valign="middle">

### Approve by talking

The plan is in front of you and its author beside it. Pick between the options that are really yours to decide. Say what you do not like, see the exact change, and take it or leave it. Talking never approves anything. Only the button does, for exactly the versions and the commit you were looking at.

</td>
<td width="58%"><img src="docs/images/en/approve.gif" alt="Choosing an option, asking for a change in the chat, applying it and approving" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### Press an agent on the map and talk

A run opens as its pipeline. Steps that are done are green and say how long they took, and the bar above tells how far it has come. Press an agent and talk with it right there. Even weeks after the run ended it goes on in the session it had, and shows what it reads to answer you.

Talking alone changes nothing. When something should change, a button goes back to that step. The work stays, the agent changes only what it has to, and the checks and approvals after it happen again.

The history is kept for each pipeline. After you change a pipeline, its versions stand side by side: how often people sent work back, how long it took, what it cost.

</td>
<td><img src="docs/images/en/talk.gif" alt="Opening a finished run from the history, pressing the developer agent on the map, and changing its step with what it offers" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### An agent is three things

Its instructions, its context and its harness: what to do, what to read and what to keep to. Everything else has a good default and stays folded away until you need it.

A harness is not something an agent may forget. Weir checks it itself: commands that have to pass, paths that may not be touched. What does not hold goes back to the agent, and nothing goes on until all of it does.

</td>
<td><img src="docs/images/en/harness.gif" alt="Setting an agent's instructions, context and harness, and seeing the checks of a finished step" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### The map is the pipeline

Lanes show who acts: people, agents, or nobody. Add a step on a line, play the flow before you run it, and watch the same map while it runs. Underneath is one readable YAML file. Change either side and the other follows, comments included.

</td>
<td><img src="docs/images/en/edit.gif" alt="Adding a step on the map, playing the flow and looking at the YAML" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### An app and its library in one go

Choose the repositories that have to change together where the work starts. They lie side by side, one agent changes them together, and each runs its own tests and gets a pull request of its own.

You approve once. The library is merged first. Checks of the app that can only pass with that change are looked at again after it, and once they pass the app is merged as well.

[How it works →](docs/first-change.md#together-with-a-shared-library)

</td>
<td><img src="docs/images/en/several.gif" alt="An app and its library are chosen in New work, approved once, and merged one after the other" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### Your own triggers and steps

A trigger that watches your tickets, a step that leaves the result on them, news in your messenger, even your own code host. You fill in one method of an interface. Weir does the settings form, the secrets, not starting twice and trying again. JavaScript and Python begin with a working example, and any other language will do. Your examples are checked on every save, without a network.

[Connect your own systems →](docs/extensions.md)

</td>
<td><img src="docs/images/en/extend.gif" alt="Making a trigger, checking it and trying it out" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### Pipelines that work from the first day

Four are there and deployed: the team standard, Anthropic's development process, the Claude Code team and OpenAI's harness engineering. **New work** says how many steps each has and how often it asks you. Pick a repository, and they run. There is nothing to build or to deploy first.

The ways of OpenAI and Anthropic are our own renderings of what they have published, each with its sources. Symphony and staged documents are there as templates too. Steps that a standard locks cannot be weakened by any repository.

</td>
<td><img src="docs/images/en/ready.gif" alt="Picking a repository under New work and looking at the pipelines that are there" width="100%" /></td>
</tr>
</table>

**Also in there**

- **Back with a reason.** When a review, a test or CI says no, the work goes back to an earlier step together with what was found. Whoever looks again first looks at whether that has been dealt with. After as many rounds as you allow a person is called, who only adds what is missing.
- **No silent passes.** A review that does not say pass or fail has not passed. A name in a condition that does not exist is an error before you deploy, and a change to dependencies, build settings or a test that was there gets a person, however small it is.
- **Merges and conflicts.** When somebody else got in first, the newest code is brought in and the agent resolves the conflict. Work that was merged can still go back to a step: it goes on from the newest code, with a new pull request.
- **GitHub, GitLab, and a GitLab of your own.** A pipeline only says "open a pull request". The place that the repository is at decides who does it. For your own GitLab, fill in its address and a token once. When CI fails, the log of the job goes back with the work.
- **Findings become rules.** Beside what a review found, and beside your own reason for sending work back, **Make it a rule** keeps it for the team, the repository or one agent. The next run follows it.
- **Many things at once.** Every run has its own checkout (a Git worktree), branch, temporary folder, conversations and results. Your folder is never touched. A pipeline with a lot to do does not hold up the others.
- **A closed home folder.** Agents and tests read and write their own checkout and the tools for builds. Your documents, other repositories and settings with passwords in them stay closed until you open them. The password for a private registry can go to the one test step that needs it, as a secret.
- **`CLAUDE.md` and `AGENTS.md` of your repository** are read on their own. Those of a folder are read when something in that folder is changed.
- **Pipelines made by asking.** Pipelines and agents are files, and the settings folder has a guide for AI in it. Open Claude Code or Codex there and say "make a pipeline that checks our dependencies every day". It writes the file and checks it. You look at the map and deploy.
- **Agents of your own**, declared once and placed into steps, several at a time if you like. Model, effort, tools, MCP servers and limits can differ for each, and you see exactly what one will be told before you run it.
- **The app's sign-in or an API key.** Agents work with the Claude Code and Codex you are signed in to, or with an API key and your own endpoint. One click in the settings changes every agent and no pipeline. When a limit is reached the run stops, and goes on from there once you have changed it.
- **Claude and OpenAI models.** Let a model of the one review what a model of the other wrote.
- **Runs that survive.** Quit in the middle, or lose power: the next start picks up at the right step. Whatever changes something outside is never repeated without asking.
- **A record** of who decided what, on which commit. It cannot be edited.
- **Pipelines that travel.** Export one with its agents and rules as a file. Keys never leave the keychain. When you bring in one that somebody else made, you first see which commands it runs and where it sends a secret, and it is deployed only after you have agreed.

## Get started

You need a Mac with macOS 13 or later, Git, and [Claude Code](https://code.claude.com/docs) or [Codex](https://developers.openai.com/codex), signed in. Node 20 or later runs the included extensions, and pull requests need the [GitHub CLI](https://cli.github.com), or an access token for GitLab.

There is no signed download yet, so build it once. That takes [Rust](https://rustup.rs) and about two minutes:

```bash
git clone https://github.com/benny1020/weir && cd weir/apps/desktop
npm ci && npm run app
```

```bash
open ../../target/release/bundle/macos/Weir.app
```

Move it to your Applications folder if you want to keep it. **See a demo first** plays the whole flow with prepared answers. It calls no model and costs nothing. A demo of how Anthropic works can be played from **For you**.

For your own work: add a repository (a Git folder you already have), pick a pipeline, say what should be different and press **Start**. [A first change, step by step →](docs/first-change.md)

## A pipeline is a file

```yaml
version: 1
name: Development
repository: order-service
triggers:
  - use: core/manual
  - use: tickets/ticket@1          # an extension of your own is used in the same way
    with: { project: ORDER, status: Ready }
    inputs: { title: "${{ event.title }}", request: "${{ event.body }}" }
steps:
  - { id: design, use: core/agent, agents: [architect@1] }
  - id: review
    use: core/agent
    run: parallel
    agents: [architecture-reviewer@1, security-reviewer@1]
    on_fail: { back_to: design, max: 2 }
  - { id: approve, use: core/approval, show: [design, review], chat_with: design }
  - { id: build, use: core/agent, writes: code, agents: [developer@1] }
  - { id: pr, use: host/pr@1 }
```

It lives in `~/Weir` with your agents and rules. Put that folder into Git to share it with your team. [All keys →](docs/yaml.md)

## What it can and cannot promise

Approvals hold back agents and pipelines. They do not hold back other programs on your computer. Agents write only to their own checkout and never commit, push or merge themselves, but they are not in a virtual machine. To be sure about merges, protect your base branch on GitHub or GitLab. [What is enforced, and how it was tested →](docs/security.md)

This is a first version for one person on one Mac. Real Codex models have taken work through a whole pipeline, and were asked about it afterwards and changed a step. For Claude Code the program was real and the model a stand-in. The four pipelines that come with the app, conversations, going back and sending work back after a review have been run with each of the two tools. Failing CI, merging and conflicts have been run on GitHub and on GitLab, with Claude Code building and Codex reviewing. Both were stand-ins as well. You can [run the same checks](scripts/tools) yourself. No real Claude model has gone through it yet, so expect rough edges there. It has no webhooks, team server or signed builds yet, and Windows and Linux are untested.

## Under the hood

A Rust core with its own small engine on SQLite, a Tauri window and a React interface. With two thousand runs in its record the core is ready in 10 ms, uses about 20 MB and answers the window in under 10 ms. The way to a model, the tool that runs it, the code host, triggers and steps each stand behind a small interface, so that one can be exchanged without the others. `weir serve` shows the same window in a browser. [How it is built →](docs/architecture.md) · [Contributing →](CONTRIBUTING.md)

## License

[Apache 2.0](LICENSE). Weir is an independent project. It is not affiliated with Anthropic or OpenAI. The templates retell what they have published, and the prompts are ours.
