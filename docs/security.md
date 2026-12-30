# What is enforced

[한국어](security.ko.md)

Weir lets models change code on your computer. This page says what holds them back, how that was tested, and where it ends.

## Agents

| | How |
| --- | --- |
| They work in a checkout of their own | A Git worktree, a branch and a temporary folder for each run. Tests and harness checks can neither read nor write the temporary folder of another run. Your own folder is never touched |
| They cannot swap their checkout | A command in the sandbox can neither move the folder of the checkout nor put a link in its place. Should there be one all the same, Weir calls no Git in it. Files from another folder could be committed otherwise |
| They cannot write elsewhere | Claude Code and Codex start each command in their own sandbox. Writing works in the checkout, temporary folders and package caches, never in a folder that programs are started from |
| They cannot commit, push or merge | `.git` cannot be written. Git hooks and file monitors are switched off for Weir's own Git commands. Only Weir commits |
| They cannot approve | There is no approval in the extension contract or the command line. Weir's records and settings cannot be changed from the sandbox, and with Claude Code not read either |
| They do not read what is yours | All of your home folder is closed, apart from their own checkout and the tools for builds, such as JDKs, Node and package caches. Your documents, other repositories, other runs, and settings that can have a password in them, such as `~/.gradle/gradle.properties` or `~/.npmrc`, are read only after you have opened them on the page of the repository. `~/.ssh`, `~/.aws` and saved sign-ins stay closed whatever the settings say. The file tools of Claude Code read nothing outside of the checkout. Codex gets the same walls when its version can close folders (tried with 0.180.0). Weir tries that out, and an older one runs without them |
| Their commands are offline | Unless the harness says `network: true`, which shows a warning. In Claude Code the ports of this computer are open to them, because many tests start a server. That includes a database or a proxy that you have running here. Codex closes ports as well |
| A change cannot rewrite its own rules | `.claude` and hooks in the checkout are not loaded. `CLAUDE.md` and `AGENTS.md` are read as they are on the base branch, so changing them does nothing to the run that does it. Those of folders are read in the checkout, and a change to one always has to be looked at |
| They do not see keys | An API key goes to the Claude Code or Codex process only. Commands it starts do not get it. With the app's own sign-in, Weir never reads its token |
| A sign-in does not travel | Nothing is started with a connection that has an address and no key. The tool would hand its own sign-in to that address |
| Keys do not slip out | The contents of changed files are searched for the usual kinds of keys and tokens before a step may finish. Values of secrets are replaced in logs. A key that is encoded or cut into pieces is not found |
| A change cannot hide | A line in `.gitattributes` could make Git show a file as binary. What is counted, shown and searched does not depend on it, that file has to be looked at, and a change that nobody can count is never a small one. A very long line counts as many |

Tests and harness checks are started by Weir itself, inside macOS `sandbox-exec`. They write and read as little as the commands of agents do, with one difference: **they have internet**, for installing packages. A test that an agent has written can send out what it can read. That is the checkout, the files that you have opened, and the secrets that you gave to that step.

## Secrets

- The key of a model connection goes to the model. No step, MCP server or extension can name it.
- An extension gets secrets of its own, and those that you pick for it in its settings.
- A secret that a command step has under `secrets` goes to that command only, and is hidden in logs and in what goes back to an agent. But the command may run tests that an agent has written, with internet, and those could read it and send it out. Use an account that can only read.
- Work that takes other repositories along can open what was not there when the pipeline was deployed: the secret of a command step also goes to the command of another repository, and an agent that sees all of them can read a file that is open for one. You get a list of that before the start, and nothing starts without it having been seen. A command that Weir runs itself reads only what is open for its own repository.
- The pull request of a repository that goes along says only which files changed there and which checks passed there. It does not say what was asked for or planned. The title, the name of the branch and the commit messages are the same, so mind the title when one of them is public. The pull request of the repository that the work is about names the others and their pull requests.
- Where the token of an extension goes is what you filled in on its page. No pipeline can change that. An `http://` address inside a private network is only used once you have said that it is all right. `http()` of the extension kit never follows on to another server.
- When a team shares the settings folder through Git, whoever can push to it also decides what agents may read and write (`readable`, `writable`). Keep it on a protected branch and review what changes.
- Proxies and certificates in your shell profile are passed on to extensions, agents and tests. If the address of a proxy has a password in it, they can see that too.
- A secret travels over `https://` only, to an address that is written in the pipeline. Its host never comes from a value. A part of its path can, and you see which. Its name has to be written there too. An address that programs could read in two ways is refused.
- A pipeline shows which secrets it sends where, which commands it runs and which addresses it calls. When a secret would go somewhere it did not go before, nothing is deployed or tried out until you have agreed. This holds for a pipeline from somebody else in particular.

## Approvals

An approval names the versions and the commit that were on screen, and is refused if either has moved. Open choices and files that must be looked at are checked by the core, not only by the window. A merge names the approved commit, so GitHub or GitLab refuses it when somebody has pushed since. The record of decisions can be added to but not changed.

Talking never approves anything, and talking alone changes nothing. An agent you talk with cannot write anything. Claude Code can only read and search files, and Codex can run commands that read, inside a sandbox that allows no writing. The tools and MCP servers it has for its work are left out, so a question cannot change a ticket or a pull request. The code of a run that has ended is read from a copy that belongs to no branch.

## Tested

- Ways out of the sandbox: writing to the home folder, changing `.git/hooks`, following a link outwards, reading the GitHub sign-in, asking the keychain, putting a `git` of its own on the `PATH`, pointing the checkout at another Git folder, moving the checkout away and putting a link there, and reading the checkout or temporary folder of another run, the repository itself or the data of other apps. All were blocked. They run with `cargo test`.
- `kill -9` at step boundaries and in the middle of steps, seven times in a row: no step was lost or done twice, and an outside step that was cut off came back as a question.
- Twelve runs of three pipelines at once: all of them began with the newest commit of the remote, nothing of one showed up in another, and the original folder stayed as it was.
- The same limits with the real Claude Code (2.1.126 and 2.1.358) against a stand-in model that asked for forbidden things, and with Codex 0.180.0 and a real model.
- Both tools with an API key and stand-in models, [from beginning to end](../scripts/tools). They were told to read `Documents` and `~/.gradle/gradle.properties` with commands and file tools, and nothing of it reached a model. Only the key of the connection was used, no command of an agent could see it, and it was in no file.

## Where it ends

- **This is not a virtual machine.** The limits keep an agent's code from approving its own work or leaving its folder. They are not made to stop hostile software that already runs on your computer.
- **Protect the branch.** What really guards `main` is GitHub or GitLab: require pull requests and a review from somebody else.
- Inside Claude Code's own sandbox, a command can still ask the keychain for the GitHub sign-in. It is offline unless you allow the internet, and the change is searched for tokens, but with `network: true`, or a proxy that runs on this computer, that protection is gone.
- What is closed is your home folder and the other runs. Files of the system, such as those in `/etc` and `/opt/homebrew`, can be read, so keep no passwords there. `~/.gitconfig` is open as well. An old Codex that cannot close folders can read the whole disk, so update it.
- Package caches are shared with the rest of your computer, so a test can change what is in them.
- **Extensions are programs you install.** They get only the secrets they list, but their internet access and commands are shown, not blocked.
- A pipeline from somebody else can bring commands of its own. They run inside the limits above, and with internet. Read what it lists before you deploy it.
- Add only repositories you trust. Like every tool that calls Git, Weir uses the settings in a repository's `.git/config`, and those can name programs.
- Agents can change files that steer the tests, such as `package.json`. Those files, changed tests and protected paths have to be opened before you can approve.
- What agents read is sent to the model you chose.
- `weir serve` listens on this computer only and needs the token it prints.

Found a hole? Please report it privately through GitHub's security advisories instead of an issue.
