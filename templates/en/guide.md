<!-- Written by Weir. Once you change it, Weir leaves it alone. -->
# The settings folder of Weir

The files in here are Weir's pipelines and agents. When a person asks for something in words, write or change them.

## In this order

1. Read something similar first. There are examples in use in `pipelines/*.yml` and `agents/<name>/<version>.yml`.
2. Write a pipeline to `pipelines/<short-name>.yml`. Use the agents that are there, and make a new one only when none fits.
3. Give an agent **instructions, context and a harness**, and nothing else. What is left out has a good default.
4. A version of an agent that was used is never changed. Write `agents/<name>/<next number>.yml` and raise the `@number` in the pipelines that use it.
5. Check it with this command, and correct it until there are no errors.

```bash
{weir} check
```

6. Say in a few words what you made, and ask the person to look at the map in the app and press **Deploy**. Deploying is theirs to do.

## A good pipeline

- No agent checks its own work. Give the review to another one, best with a model of another provider.
- Reviews and tests say where to go back to: `on_fail: { back_to: build, max: 2 }`. What they found goes along by itself.
- Put a `core/approval` in front of whatever is hard to undo, such as merging, releasing or sending something out.
- What must hold belongs in the harness and not in the instructions.
- Never write a key or a password into a file. Name the secret, and let the person enter its value in the app.
- Change `standards/` and `weir.yml` only when you are asked for exactly that.
- When a command needs a password, give it to that step alone with `with.secrets: { VARIABLE: saved-name }` of `core/command`. Add to `readable` of a repository only when you are asked to.
- Make pull requests with `host/pr@1`, `host/checks@1` and `host/merge@1`. They are the same on GitHub and GitLab.

## When something is missing

Watching a system that you use, or leaving something there, is the work of an **extension**. The kinds are trigger, step, notifier and host.

```bash
mkdir -p ~/WeirExtensions && cd ~/WeirExtensions && {weir} ext new tickets --kind trigger --lang js
```

Read the `README.md` in the new folder and keep to it. Go on until everything in `{weir} ext check tickets` is ok. The person installs it and enters its token, in the app under **Extensions**.

---

