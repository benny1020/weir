# A first change, from start to end

[한국어](first-change.ko.md)

One small piece of work in a real repository. Ten minutes are enough.

## 1. Sign in

```bash
claude auth login
```

```bash
gh auth login
```

With Codex, run `codex login` as well. **Settings → Model connections → Test** asks the model something short, so you know that it answers. For your own gateway, add its address and key on the same page, then pick it under **Connection** in an agent.

## 2. Add a repository

Press **Add** on the left and choose a Git folder you already have. The base branch and the test and lint commands are filled in for you. Look at three things:

- **The test command.** Every run starts from a fresh checkout, without `node_modules` and the like. Include installing if it is needed: `npm ci && npm test`. It runs in a sandbox: it has internet, but outside the repository it can only write to package caches.
- **Protected paths.** What a person always has to see, such as payments, permissions or database changes: `src/payment/**`, `migrations/**`.
- **Rules.** A few lines that agents always have to know, or documents from the repository.

**Add** opens a development pipeline made from the team standard.

## 3. Deploy

Look over the map and press **Deploy**. Click a step to see who does what. **Play it** walks through the order once. Anything that needs fixing shows beside the button.

## 4. Start work

Under **New work**, say what should be different. Describe the result rather than the way.

> When a coupon is worth more than the order, the total goes below zero. Keep it at zero or more.

Then wait. After the analysis and the design, a change of more than three files or in a protected path stops and shows you the plan. A smaller one goes straight on and asks you once at the end.

## 5. Decide

When you are told, open **For you**.

- Pick where there is something to choose. One option is suggested, and you can write your own.
- If you do not like something, say so in the chat on the right. Select a sentence in the document to talk about that part. You see the exact change first. After **Make this change** the reviews and tests run again, and it comes back to you.
- Before the last approval, look at the **Code** tab. Protected paths, changed tests and files that steer the checks have to be opened before you can approve.

With a GitHub repository, the pull request is open and its checks have passed before you are asked. Sixty seconds after you approve, exactly that commit is merged. To merge by hand, take the **Merge** step out of the pipeline.

## When it gets stuck

| What you see | What to do |
| --- | --- |
| "Not signed in, or its sign-in has expired" | Run the command on the page in a terminal, then **Try this step again** |
| Tests fail only in the sandbox | Add the folder they write to under the repository's **More folders**. For tests that need a database or Docker, a separate unit test command is better |
| An agent keeps failing at the same place | Choose **From an earlier step** and say what to do differently |
| You worry about cost | Lower the pipeline's cost limit (30 dollars to begin with), and give the analysts a smaller model |

To share it with your team, put `~/Weir` into a private repository or send a pipeline with **Export**. Keys are in neither.
