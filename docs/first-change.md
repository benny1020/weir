# A first change, from start to end

[한국어](first-change.ko.md)

One small piece of work in a real repository. Ten minutes are enough.

## 1. Sign in

```bash
claude auth login
```

With GitHub:

```bash
gh auth login
```

With GitLab, you are asked for its address and an access token when you add a repository. Make one with the scope `api` under **Preferences → Access tokens** on GitLab.

With Codex, run `codex login` as well. **Settings → Model connections → Test** asks the model something short, so you know that it answers. To use an API key or your own gateway instead of the app's sign-in, press **Add an API key** on the same page and choose for each tool which way it works. One click changes every agent, and one click takes it back.

## 2. Add a repository

Press **Add** on the left and choose a Git folder you already have. The base branch, the test command and the code host are filled in for you. Look at four things:

- **The code host.** The address of `origin` tells GitHub from GitLab. If it does not know yours, choose it, and fill in its address and a token right below. That is only needed once.
- **The test command.** This is the only command you need. Every run starts from a fresh checkout, without `node_modules` and the like. Include installing if it is needed: `npm ci && npm test`. It runs in a sandbox: it has internet, but of your home folder it only reads and writes its own checkout and the tools for builds.
- **Your settings for build tools.** When you have a `~/.npmrc`, `~/.gradle/gradle.properties` or `~/.m2/settings.xml` that this repository looks like it needs, it is listed. They can have passwords in them, so they are closed until you tick them. If a password is all that is needed, give it to the test step of the pipeline as a secret instead.
- **Protected paths.** What a person always has to see, such as payments, permissions or database changes: `src/payment/**`, `migrations/**`.
- **Rules.** `CLAUDE.md` and `AGENTS.md` of the repository are read on their own. Add a few lines, or other documents, if there is more to know.

**Add** takes you straight to **New work**.

## 3. Pick a pipeline

Four pipelines are ready to use. They work in any repository.

| Pipeline | When |
| --- | --- |
| Development | The one to begin with. Two approvals: the plan and the result |
| Anthropic's development process | Intent, spec and plan are kept as documents, and people approve as much as the risk asks for |
| Claude Code team | When trying a prototype is faster than describing it |
| OpenAI harness engineering | To let it run to the end in a repository with good tests and documents |

The map of the one you pick is drawn beside it. To change it, open it under **Pipelines**, edit its steps and press **Deploy**. **New pipeline** makes one for a single repository, which you choose first. One that starts by itself, from tickets or on a schedule, needs that. **Add** on the page of a repository goes there with that one chosen.

## 4. Start work

Say what should be different. Describe the result rather than the way.

> When a coupon is worth more than the order, the total goes below zero. Keep it at zero or more.

Then wait. After the analysis and the design, a change of more than three files or in a protected path stops and shows you the plan. A smaller one goes straight on and asks you once at the end.

## 5. Decide

When you are told, open **For you**.

- Pick where there is something to choose. One option is suggested, and you can write your own.
- If you do not like something, say so in the chat on the right. Select a sentence in the document to talk about that part. You see the exact change first. After **Make this change** the reviews and tests run again, and it comes back to you.
- When a review or a test says no, the work goes back to the step that builds it, together with what was found. After as many rounds as the pipeline allows you are called. **Go back to Development** takes the findings along, so add only what is missing.
- Before the last approval, look at the **Code** tab. Protected paths, changed tests and files that steer the checks have to be opened before you can approve.

With a repository on GitHub or GitLab, the pull request is open and its checks have passed before you are asked. Sixty seconds after you approve, exactly that commit is merged. To merge by hand, take the **Merge** step out of the pipeline.

## 6. Ask and adjust afterwards

**History** in the list of pipelines shows every run of one pipeline. Open a run and you see its pipeline, with colours and a bar that tell how far it has come.

Press an agent on the map to talk with it.

- Ask freely, such as "Why did you do it this way?". The agent goes on in the session it had, and reads the code again when it needs to. While you talk it cannot change files or use MCP servers. An answer from Claude Code appears as it is written, one from Codex all at once when it is done.
- When something should change, the answer comes with **A change it offers**. **Change it in this step** goes back to the same run. **Start as new work** opens a new request that is already filled in.
- An agent that failed can tell you why.

To go back without talking, press a step and choose **Go back here**. There are three ways.

| Way | Code | Agent |
| --- | --- | --- |
| Change the work that is there | stays | goes on in its conversation |
| Take this step back and do it again | what changed from this step on is thrown away | starts afresh |
| Throw everything away and start over | the branch is emptied | everyone starts afresh |

Either way the checks and approvals after it happen again. So do steps in front of it that were left out at first and caught up later, when the new change is large as well. If a step in front was changed on top of the code of this one, that code cannot be taken out from under it. It stays, and you are told. What was changed outside is not undone. Work that was merged goes on from the newest code, with a new pull request.

Talking costs model time as well. It is shown apart from the cost of the run.

## 7. Not the same finding again

Agents forget everything when a run ends. What stays is the rules. Press **Make it a rule** beside something that a review found, or beside your own reason for sending work back. Word it so that it fits other work, and choose who follows it: the team, this repository or one agent. You are asked which deployed pipelines should take it over right away.

## Together with a shared library

A feature of an app sometimes needs a change in the library that it uses. Then both are changed in one run.

In **New work**, choose the repository that the work is about (the app). Press **Another repository to change with it** below, and add the library. You can add several. They are merged in the order in which you add them, before the app. This works with every pipeline, but not for runs that a ticket or a schedule starts by itself.

| | |
| --- | --- |
| Folders | They lie side by side under the names they have on your computer. A build of the app that takes `../common` gets the library as it is being changed |
| Agents | One agent sees and changes all of them. The rules (`CLAUDE.md`, `AGENTS.md`) of each repository are read |
| Tests | Each repository runs its own test command, the library first |
| Pull requests | One for each repository that has changed, and none where nothing has. The title is the same in all, the request and the plan are only in the one of the app |
| Approval | You see all of it at once. A change in two repositories never counts as a small one. When the code of either changes after an approval, that approval no longer counts |
| Merging | The library is merged first, and the app once its checks pass |

**When the app takes the library from a registry,** its tests and its CI cannot see the change before a new version is published.

- The tests in the run can take the folder beside it. With Gradle, write the test command of the app like this. It takes the folder only when the library is changed as well.

  ```bash
  ./gradlew test $([ -d ../common ] && echo --include-build ../common)
  ```

- The CI of the app fails until the library is merged and published. Weir sends no agent back for that. The approval says which checks have not passed. Once you approve, the library is merged and the run waits. Publish the new version and run the CI of the app again: when it passes, the app is merged as well.

If the tests of the library are given a secret too, or a file is open for one of the two only, you see what opens before you start.

## When it gets stuck

| What you see | What to do |
| --- | --- |
| "Not signed in, or its sign-in has expired" | Run the command on the page in a terminal, then **Try this step again** |
| "Has used up its limit" | Press **Try this step again** when the limit has reset, or change to an API key under **Model connections** and press it then. Nothing that was done is lost |
| Tests fail only in the sandbox | The end of the error says which file is closed. If it is really needed, add it under **More to open** on the page of the repository. `npx` with a package that is not installed is refused too, so add it to devDependencies. A 401 or 404 from a private registry can mean that a file such as `~/.npmrc` is closed. For tests that need a database or Docker, a separate unit test command is better |
| An agent keeps failing at the same place | Choose **Go back to a step** and say what to do differently |
| "does not accept GITLAB_TOKEN" | The token has expired or does not have the scope `api`. Enter a new one under **Extensions**, GitLab, then **Try this step again** |
| The repository is at one server and the GitLab in the settings is another | Change the address under **Code host** on the page of the repository. The token has to come from that GitLab too |
| A server of your own has a certificate that is not trusted | It works when the certificate is in the keychain of this Mac and Node is 24.6 or newer. [Proxies and certificates](extensions.md#proxies-and-certificates) has more |
| A new ticket or issue starts nothing | The list of **Pipelines** says why, under what it starts with. Whatever was there before you switched it on does not start |
| "The pull request conflicts" | Somebody else changed the same lines first. Do the step that builds it again: the newest code is brought in and the agent resolves it |
| You worry about cost | Lower the pipeline's cost limit (30 dollars to begin with), and give the analysts a smaller model. Codex tells its tokens and not its cost, so a limit in dollars does not hold it. Use the time limit of the agent |

## With a team

- **Runs and their records are on each person's Mac.** There is no server, so nobody can see or approve the runs of somebody else. When the Mac is off a run stops, and goes on the next time.
- **Whoever uses that Mac approves.** If a second person has to look, protect the base branch on GitHub or GitLab and require a review. Weir waits for that review before it merges.
- **Git keeps the way of working the same.** Share `~/Weir` as a private repository, and pipelines, agents and rules are the same for everybody. Nobody can weaken a step that the standard locks.
- **Start small.** Take one repository and a few pieces of work that fit into a day, look at what they cost and how often they came back, then go further. One run is one change. Work of more than 1500 lines gets better, and is easier to approve, when it is split.
- **Watch the disk.** Every run builds in a new checkout. It is deleted at the end, but stays while a run waits. Set **Settings → Runs at once** to what your disk can hold.

## Ask an AI to make one

You do not have to build pipelines and agents yourself. Open Claude Code or Codex in the settings folder and say what you want. It reads the guide in there (`AGENTS.md`), writes the files and checks them.

```bash
cd ~/Weir && claude
```

> Make a pipeline that looks for vulnerable dependencies every morning at nine and, when there is something to fix, opens a pull request after a review.

What it made shows up under **Pipelines**. Look at the map and press **Deploy**.

To share it with your team, put `~/Weir` into a private repository or send a pipeline with **Export**. Keys are in neither.
