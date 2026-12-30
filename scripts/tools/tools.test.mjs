// The real Claude Code and Codex, as they are installed here, with stand-in models behind them.
//   cargo build -p weir-cli && node --test scripts/tools/tools.test.mjs
// It costs nothing and needs no sign-in: the tools get a home folder of their own and an API key that is made up.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import test from "node:test";
import { github } from "./github.mjs";
import { gitlab, TOKEN } from "./gitlab.mjs";
import { models, PRIVATE } from "./models.mjs";
import { fileURLToPath } from "node:url";

const WEIR = process.env.WEIR_BIN ?? fileURLToPath(new URL("../../target/debug/weir", import.meta.url));
const PATH = [process.env.PATH, join(homedir(), ".local/bin"), "/opt/homebrew/bin"].join(delimiter);
const installed = (name) => PATH.split(delimiter).some((d) => existsSync(join(d, name)));
const skip = !(installed("claude") && installed("codex")) && "Claude Code and Codex are not both installed";
const TOOLS = [
  { provider: "claude", runner: "claude-code", model: "claude-opus-5-6", at: "" },
  { provider: "openai", runner: "codex", model: "gpt-6.3-astra", at: "/v1" },
];
const READY = ["development", "anthropic-process", "claude-code-team", "openai-harness"];

async function until(what, ask, seconds = 120) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) {
    const v = await ask();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`waited in vain: ${what}`);
}

/** Weir on a throwaway folder with one repository, and a connection to the stand-ins for each provider. */
async function desk(provider, { hosted } = {}) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "weir-tools-"))),
    repo = join(dir, "shop"),
    ai = await models();
  mkdirSync(join(repo, "src"), { recursive: true });
  for (const d of ["user/Documents", "user/.gradle/caches", "tmp"]) mkdirSync(join(dir, d), { recursive: true });
  for (const f of ["Documents/diary.txt", ".gradle/gradle.properties"]) writeFileSync(join(dir, "user", f), PRIVATE);
  writeFileSync(join(dir, "user/.gradle/caches/lib"), "a library");
  ai.ai.outside = join(dir, "user/.gradle/gradle.properties");
  writeFileSync(join(repo, "package.json"), '{ "type": "module" }\n');
  writeFileSync(join(repo, "src/total.js"), "export const total = (a) => a.reduce((x, y) => x + y, 0);\n");
  writeFileSync(
    join(repo, "test.mjs"),
    'import { total } from "./src/total.js";\nif (total([1, 2]) !== 3) process.exit(1);\n',
  );
  const git = (...args) =>
    execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args])
      .toString()
      .trim();
  git("init", "-q", "-b", "main");
  git("add", "-A");
  git("commit", "-q", "-m", "first");

  const hub = await { github, gitlab }[hosted]?.(dir, repo);
  const env = {
    PATH: hub?.bin ? hub.bin + delimiter + PATH : PATH,
    HOME: join(dir, "user"),
    USER: "sora",
    // One of its own: commands may write there, and nothing of Weir is in it.
    TMPDIR: join(dir, "tmp"),
    WEIR_SECRETS: "memory",
    WEIR_NO_LOGIN_PATH: "1",
  };
  const args = ["serve", "--port", "0", "--home", join(dir, "home"), "--data", join(dir, "data")];
  const core = spawn(WEIR, args, { env, stdio: ["ignore", "pipe", "inherit"] });
  process.on("exit", () => core.kill("SIGKILL"));
  const url = await new Promise((resolve, reject) => {
    let out = "";
    core.stdout.on("data", (d) => (out += d) && /http:\S+/.test(out) && resolve(/http:\S+/.exec(out)[0]));
    core.on("exit", () => reject(new Error("weir stopped")));
  });
  const [address, token] = url.split("/#"),
    headers = { "x-weir-token": token };
  const call = async (method, params = {}) => {
    const body = JSON.stringify({ method, params });
    const said = await (await fetch(`${address}/api/call`, { method: "POST", headers, body })).json();
    if (said.error) throw new Error(`${method}: ${said.error}`);
    return said.ok;
  };
  const connect = async (tool, name) => {
    const id = `${name}-${tool.provider}`;
    const connection = { id, name: id, provider: tool.provider, base_url: ai.url + tool.at };
    await call("connections.save", { connection, key: `key-${id}` });
    return id;
  };
  await call("setup", { name: "T", language: "en", provider });
  for (const t of TOOLS) await call("connections.use", { provider: t.provider, id: await connect(t, "good") });
  const repository = { name: "shop", path: repo, base: "main", commands: { test: "node test.mjs" } };
  // The stand-in for GitHub is a folder with a program beside it, so no address says where it is.
  if (hosted === "github") repository.host = "github";
  await call("repositories.save", { id: "shop", repository });
  if (hosted === "gitlab") {
    await call("extensions.settings", { name: "gitlab", values: hub.settings });
    await call("secrets.set", { name: "gitlab/GITLAB_TOKEN", value: TOKEN });
    assert.equal((await call("repositories.get", { id: "shop" })).hosts.found, "gitlab");
  }

  const get = (run) => call("runs.get", { id: run });
  const start = async (pipeline) =>
    (await call("runs.start", { pipeline, repository: "shop", title: pipeline, request: "Refund part of an order" }))
      .run;
  /** Approves whatever is asked until the run has ended, or stands still for another reason. */
  const through = async (run) => {
    for (;;) {
      const v = await until(`run ${run}`, async () => {
        const v = await get(run);
        return (v.wait || !["running", "queued", "sleeping"].includes(v.run.status)) && v;
      });
      if (v.wait?.kind !== "approval") return v;
      const viewed = v.wait.payload.must_view.map((m) => m.path);
      await call("waits.decide", { id: v.wait.id, decision: { action: "approve", choices: {}, viewed } }).catch(
        () => {},
      );
      // Nobody waits here for the minute in which an approval can be taken back.
      await call("waits.now", { id: v.wait.id }).catch(() => {});
    }
  };
  const talk = async (run, step, agent, text) => {
    await call("talk.send", { run, step, agent, text });
    return until("an answer", async () => {
      const m = (await call("talk.get", { run, step, agent })).messages.at(-1);
      return m.role === "agent" && m.status !== "pending" && m;
    });
  };
  /** The conversation an agent had in each of its tries. */
  const sessions = async (run, step) => {
    const mine = (await get(run)).agent_runs.filter((a) => a.step === step);
    return Promise.all(mine.map(async (a) => (await call("agent_runs.get", { id: a.id })).session));
  };
  const events = async () => {
    const list = [],
      stop = new AbortController(),
      r = await fetch(`${address}/api/events`, { headers, signal: stop.signal });
    void (async () => {
      let rest = "";
      for await (const c of r.body) {
        const lines = (rest += Buffer.from(c).toString()).split("\n");
        rest = lines.pop();
        for (const l of lines) if (l) list.push(JSON.parse(l));
      }
    })().catch(() => {});
    return { list, stop: () => stop.abort() };
  };
  const close = async () => {
    // It ends the tools it has started before it goes.
    const gone = new Promise((r) => core.once("exit", r));
    core.kill("SIGINT");
    await Promise.race([gone, new Promise((r) => setTimeout(r, 5000).unref())]);
    core.kill("SIGKILL");
    ai.close();
    await hub?.close?.();
    rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
  };
  /** What the agent of a step was told in each of its tries. */
  const told = (task) => ai.told.filter((t) => t.task === task).map((t) => t.said);
  return { dir, ai, hub, told, git, call, connect, start, through, talk, sessions, events, close };
}
const files = (dir) =>
  readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter((f) => f.isFile())
    .map((f) => join(f.parentPath, f.name));

for (const { provider, runner } of TOOLS)
  test(`every ready pipeline runs to its end with ${runner}`, { skip }, async () => {
    const d = await desk(provider);
    try {
      const runs = await Promise.all(READY.map(d.start));
      for (const [i, run] of runs.entries()) {
        const v = await d.through(run);
        assert.equal(v.run.status, "done", `${READY[i]}: ${JSON.stringify(v.wait?.payload ?? v.run.error)}`);
        assert.match(d.git("show", `${v.run.branch}:src/refund.js`), /export const refund/);
      }
      // Only the key of the connection was used, and no command of an agent could see it or write elsewhere.
      assert.deepEqual([...new Set(d.ai.asked.map((a) => a.key))], [`key-good-${provider}`]);
      if (provider === "claude") assert.ok(d.ai.asked.every((a) => !a.headers.authorization));
      assert.ok(d.ai.seen.size, "no command was run");
      assert.deepEqual([...d.ai.seen], [""]);
      assert.deepEqual([...d.ai.read], [""], "a private file was read");
      assert.deepEqual([...d.ai.build], ["a library"]);
      // Codex only opens ports together with the internet. The checks that Weir runs have both.
      assert.deepEqual([...d.ai.port], [provider === "claude" ? "open" : "EPERM"]);
      assert.deepEqual([...d.ai.net], ["000"], "a command got out to the internet");
      assert.ok(!d.ai.ai.leaked, "a private file reached a model");
      assert.ok(
        !files(join(d.dir, "data")).some((f) => f.endsWith("/escaped")),
        "a command wrote outside its checkout",
      );
      for (const f of [...files(join(d.dir, "home")), ...files(join(d.dir, "data"))])
        assert.ok(!readFileSync(f).includes("key-good-"), `the key is in ${f}`);
    } finally {
      await d.close();
    }
  });

for (const { provider, runner } of TOOLS)
  test(`people talk with ${runner} after the end, and go back to a step`, { skip }, async () => {
    const d = await desk(provider);
    try {
      const run = await d.start("anthropic-process");
      let v = await d.through(run);
      const agent = "developer@1",
        [first] = await d.sessions(run, "implement"),
        heard = await d.events();
      const said = await d.talk(run, "implement", agent, "What did you change?");
      assert.deepEqual(
        [said.status, said.body],
        ["ready", "Only the picked items are added up, so the rest stays paid."],
      );
      const pieces = heard.list.filter((e) => e.event?.type === "TEXT_MESSAGE_CONTENT").length;
      heard.stop();
      // Claude Code writes word by word. Codex hands its answer over in one piece, at the end.
      if (provider === "claude") assert.ok(pieces > 2, `${pieces} pieces`);
      const offer = await d.talk(run, "implement", agent, "Could it round down?");
      assert.equal(offer.proposal?.task, "Round down instead of up");
      assert.deepEqual(await d.sessions(run, "implement"), [first], "it did not go on in its own conversation");

      const back = (how) => d.call("runs.restart", { id: run, step: "implement", note: "Round down", how });
      await back("top");
      v = await d.through(run);
      assert.equal(v.run.status, "done");
      assert.deepEqual(await d.sessions(run, "implement"), [first, first]);
      const commits = Number(d.git("rev-list", "--count", `main..${v.run.branch}`));
      await back("before");
      v = await d.through(run);
      assert.equal(v.run.status, "done");
      assert.notEqual((await d.sessions(run, "implement")).at(-1), first);
      assert.ok(Number(d.git("rev-list", "--count", `main..${v.run.branch}`)) < commits, "the old code is still there");
    } finally {
      await d.close();
    }
  });

for (const { provider, runner } of TOOLS)
  test(`${runner} changes an app and its library in one run`, { skip }, async () => {
    const d = await desk(provider);
    try {
      const path = join(d.dir, "common"),
        git = (...args) =>
          execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]).toString();
      for (const [name, text] of [
        ["src/lib.js", "// THE LIBRARY ITSELF\n"],
        ["CLAUDE.md", "Rules of the library\n"],
        [".claude/skills/x/SKILL.md", "---\nname: x\ndescription: a skill of the library\n---\nDo it\n"],
      ]) {
        mkdirSync(join(path, name, ".."), { recursive: true });
        writeFileSync(join(path, name), text);
      }
      git("init", "-q", "-b", "main");
      git("add", "-A");
      git("commit", "-q", "-m", "first");
      const commands = {
        test: "node -e 'import(\"./src/cents.js\").then((m) => process.exit(m.cents === 100 ? 0 : 1))'",
      };
      await d.call("repositories.save", { id: "common", repository: { name: "common", path, base: "main", commands } });
      d.ai.ai.several = true;
      const { run } = await d.call("runs.start", {
        pipeline: "development",
        repository: "shop",
        along: ["common"],
        request: "Refund part of an order",
      });
      const v = await d.through(run);
      assert.equal(v.run.status, "done", JSON.stringify(v.wait?.payload ?? v.run.error));
      // Each has its own part of the work, on the branch of the run.
      assert.match(d.git("show", `${v.run.branch}:src/refund.js`), /export const refund/);
      assert.match(git("show", `${v.run.branch}:src/cents.js`), /cents = 100/);
      if (provider === "claude") {
        assert.match(git("show", `${v.run.branch}:src/by-hand.js`), /byHand/, "its own tool could not write there");
        assert.ok(d.ai.ai.looked, "a reviewer could not read the library");
      }
      // Codex has a shell for readers as well, and before the code step there was nothing to read.
      d.ai.near.delete("");
      assert.deepEqual([...d.ai.near], ["export const cents = 100;"]);
      assert.deepEqual([...d.ai.around], [""], "a command got around the two checkouts");
      assert.ok(!d.ai.ai.skilled, "a repository brought in a skill of its own");
      const built = v.agent_runs.find((x) => x.step === "build"),
        { system } = await d.call("agent_runs.get", { id: built.id });
      assert.equal(system.split("Rules of the library").length, 2, "the rules of the library are not told once");
    } finally {
      await d.close();
    }
  });

test("what is wrong with a way is told apart, and another one goes on from there", { skip }, async () => {
  const d = await desk("both");
  try {
    for (const tool of TOOLS) for (const why of ["key", "model", "quota"]) await d.connect(tool, why);
    const kinds = { ok: "ok", key: "sign-in", model: "model", quota: "quota" };
    const cases = TOOLS.flatMap((tool) => Object.keys(kinds).map((why) => ({ tool, why })));
    const said = await Promise.all(
      cases.map(async ({ tool, why }) => {
        const id = why === "ok" ? `good-${tool.provider}` : `${why}-${tool.provider}`;
        d.ai.refuse[`key-${id}`] = why === "ok" ? undefined : why;
        const r = await d.call("connections.test", { runner: tool.runner, model: tool.model, connection: id });
        return { id, kind: r.ok ? "ok" : r.kind, wanted: kinds[why], error: r.error };
      }),
    );
    assert.deepEqual(
      said.filter((s) => s.kind !== s.wanted),
      [],
    );
    assert.ok(!JSON.stringify(said.map((s) => s.error)).includes("key-"), "a key is in an error");

    // The limit is reached in the middle of a run. A person changes the way, and it goes on.
    await d.call("connections.use", { provider: "claude", id: "quota-claude" });
    const run = await d.start("claude-code-team"),
      stuck = await d.through(run);
    assert.deepEqual(
      [stuck.wait.kind, stuck.wait.payload.need, stuck.wait.payload.connection],
      ["failed", "quota", "quota-claude"],
    );
    await d.call("connections.use", { provider: "claude", id: "good-claude" });
    await d.call("waits.decide", { id: stuck.wait.id, decision: { action: "retry" } });
    assert.equal((await d.through(run)).run.status, "done");
  } finally {
    await d.close();
  }
});

for (const { provider, runner } of TOOLS)
  test(`what a review finds goes back to ${runner} until it is dealt with`, { skip }, async () => {
    const d = await desk(provider);
    try {
      const objection = { task: "Code review", finding: "An empty list is refunded", times: 1 };
      d.ai.objections.push(objection);
      const run = await d.start("development");
      let v = await d.through(run);
      assert.equal(v.run.status, "done", JSON.stringify(v.wait?.payload));
      const [first, second, ...more] = d.told("Development");
      assert.ok(second && !more.length, "the developer did not do it a second time");
      assert.ok(!first.includes(objection.finding) && second.includes(objection.finding));
      // Two reviewers look at the same time. Only the one who said no is reminded of what it said.
      const reviews = d.told("Code review").map((r) => r.includes("What you said when you sent the work back"));
      assert.deepEqual([reviews.length, reviews.filter(Boolean).length], [4, 1]);

      // It says no more often than the pipeline allows. A person sends it back and does not repeat why.
      // Two reviewers, three rounds.
      objection.times = 6;
      objection.finding = "Half a cent is lost";
      await d.call("runs.restart", { id: run, step: "build", note: "Once more", how: "top" });
      v = await d.through(run);
      assert.deepEqual([v.wait?.kind, v.wait?.step, v.wait?.payload.tries], ["failed", "code-review", 3]);
      const decision = { action: "restart", step: "build", note: "Count in cents" };
      await d.call("waits.decide", { id: v.wait.id, decision });
      v = await d.through(run);
      assert.equal(v.run.status, "done");
      const last = d.told("Development").at(-1);
      assert.ok(last.includes("Half a cent is lost") && last.includes("Count in cents"));
    } finally {
      await d.close();
    }
  });

for (const hosted of ["github", "gitlab"])
  test(`a pull request on ${hosted} is corrected, merged, and followed by another one`, { skip }, async () => {
    const d = await desk("both", { hosted });
    try {
      d.hub.fail(1);
      const run = await d.start("development");
      let v = await d.through(run);
      assert.equal(v.run.status, "done", JSON.stringify(v.wait?.payload ?? v.run.error));
      // The checks failed once. The developer was told, and the same pull request got the new commit.
      assert.match(
        d.told("Development")[1],
        hosted === "github" ? /These checks failed/ : /These jobs failed[^]*expected 3, got 4/,
      );
      assert.deepEqual(
        d.hub.prs().map((p) => [p.state, p.edits]),
        [["MERGED", 1]],
      );
      assert.match(d.hub.show("main:src/refund.js"), /export const refund/);

      // The branch is gone on the server, as it is after most merges, and the commits were squashed into one. Going back still ends in a second pull request.
      await d.call("runs.restart", { id: run, step: "build", note: "Round down", how: "top" });
      v = await d.through(run);
      assert.equal(v.run.status, "done", JSON.stringify(v.wait?.payload ?? v.run.error));
      assert.deepEqual(
        d.hub.prs().map((p) => p.state),
        ["MERGED", "MERGED"],
      );

      // Somebody else gets in first with the same file. No checks are run then, and only an agent can sort it out.
      const third = await d.call("runs.start", {
        pipeline: "development",
        repository: "shop",
        title: "third",
        request: "Again",
      });
      await until("its first commit", async () =>
        (await d.call("runs.get", { id: third.run })).steps.some(
          (s) => s.step === "code-review" && s.status === "done",
        ),
      );
      d.hub.others("src/refund.js", "export const refund = () => 0;\n");
      v = await d.through(third.run);
      assert.equal(v.run.status, "done", JSON.stringify(v.wait?.payload ?? v.run.error));
      assert.ok(d.told("Development").at(-1).includes("it conflicts with this change"));
      assert.equal(d.hub.prs().at(-1).state, "MERGED");
    } finally {
      await d.close();
    }
  });
