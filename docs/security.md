# What is enforced

[한국어](security.ko.md)

Weir lets models change code on your computer. This page says what holds them back, how that was tested, and where it ends.

## Agents

| | How |
| --- | --- |
| They work in a checkout of their own | A Git worktree for each run. Your own folder is never touched |
| They cannot write elsewhere | Claude Code and Codex start each command in their own sandbox. Writing works in the checkout, temporary folders and package caches, never in a folder that programs are started from |
| They cannot commit, push or merge | `.git` cannot be written. Git hooks and file monitors are switched off for Weir's own Git commands. Only Weir commits |
| They cannot approve | There is no approval in the extension contract or the command line. Weir's records and settings cannot be read from the sandbox |
| Their commands are offline | Unless the harness says `network: true`, which shows a warning |
| Project files cannot steer them | `.claude`, hooks, `CLAUDE.md` and `AGENTS.md` in the checkout are not loaded. Rules come from the deployed snapshot |
| They do not see keys | An API key goes to the Claude Code or Codex process only. Commands it starts do not get it. With the app's own sign-in, Weir never reads its token |
| A sign-in does not travel | Nothing is started with a connection that has an address and no key. The tool would hand its own sign-in to that address |
| Keys do not slip out | The change is searched for keys and tokens before a step may finish. Values of secrets are replaced in logs |

Tests and harness checks are started by Weir itself, inside macOS `sandbox-exec` with the same limits. They cannot read `~/.ssh`, `~/.config/gh`, `~/.aws`, `~/.kube`, the sign-ins of `gcloud` and `az`, or the keychain. They do have internet, for installing packages.

## Approvals

An approval names the versions and the commit that were on screen, and is refused if either has moved. Open choices and files that must be looked at are checked by the core, not only by the window. A merge names the approved commit, so GitHub refuses it when somebody has pushed since. The record of decisions can be added to but not changed.

Talking never approves anything, and talking alone changes nothing. An agent you talk with cannot write anything. Claude Code can only read and search files, and Codex can run commands that read, inside a sandbox that allows no writing. The tools and MCP servers it has for its work are left out, so a question cannot change a ticket or a pull request. The code of a run that has ended is read from a copy that belongs to no branch.

## Tested

- Ways out of the sandbox: writing to the home folder, changing `.git/hooks`, following a link outwards, reading the GitHub sign-in, asking the keychain, putting a `git` of its own on the `PATH`, and pointing the checkout at another Git folder. All were blocked. They run with `cargo test`.
- `kill -9` at step boundaries and in the middle of steps, seven times in a row: no step was lost or done twice, and an outside step that was cut off came back as a question.
- The same limits with the real Claude Code (2.1.126 and 2.1.358) against a stand-in model that asked for forbidden things, and with Codex 0.180.0 and a real model.
- Both tools with an API key and stand-in models, [from beginning to end](../scripts/tools). Only the key of the connection was used, no command of an agent could see it, and it was in no file.

## Where it ends

- **This is not a virtual machine.** The limits keep an agent's code from approving its own work or leaving its folder. They are not made to stop hostile software that already runs on your computer.
- **Protect the branch.** What really guards `main` is GitHub: require pull requests and a review from somebody else.
- Inside Claude Code's own sandbox, a command can still ask the keychain for the GitHub sign-in. It is offline unless you allow the internet, and the change is searched for tokens, but `network: true` gives up that protection.
- `~/.npmrc` and `~/.docker/config.json` can be read, because installing packages often needs them. Codex can read the whole disk, though not write to it. Keep tokens that matter out of plain files.
- Package caches are shared with the rest of your computer, so a test can change what is in them.
- **Extensions are programs you install.** They get only the secrets they list, but their internet access and commands are shown, not blocked.
- Agents can change files that steer the tests, such as `package.json`. Those files, changed tests and protected paths have to be opened before you can approve.
- What agents read is sent to the model you chose.
- `weir serve` listens on this computer only and needs the token it prints.

Found a hole? Please report it privately through GitHub's security advisories instead of an issue.
