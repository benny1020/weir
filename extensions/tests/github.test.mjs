// The GitHub extension against a stand-in `gh` that answers from a script and writes down what it was asked.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const main = fileURLToPath(new URL("../github/main.mjs", import.meta.url));
const PR = { number: 7, url: "https://github.com/a/b/pull/7", state: "OPEN", isDraft: false, headRefOid: "aaa" };

function ask(method, answers, { config = {}, run = {}, report = "", prepare = () => {} } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "weir-gh-"));
  try {
    prepare(dir);
    const gh = join(dir, "gh");
    writeFileSync(
      gh,
      `#!${process.execPath}
const { appendFileSync, readFileSync } = require("node:fs"), args = process.argv.slice(2);
const said = ${JSON.stringify(answers)}, note = (l) => appendFileSync(${JSON.stringify(join(dir, "asked"))}, l + "\\n");
note(args.join(" "));
if (args.includes("--body-file")) note("body: " + readFileSync(0, "utf8").replaceAll("\\n", "|"));
const hit = Object.keys(said).find((k) => args.join(" ").startsWith(k));
if (hit === undefined) { console.error("unexpected: " + args.join(" ")); process.exit(1); }
console.log(typeof said[hit] === "string" ? said[hit] : JSON.stringify(said[hit]));`,
    );
    chmodSync(gh, 0o755);
    const params = { config, report, dry_run: false, run: { dir, branch: "weir/1", sha: "aaa", ...run }, context: {} };
    const { stdout } = spawnSync(process.execPath, [main], {
      input: JSON.stringify({ id: 1, method, params }) + "\n",
      env: { ...process.env, PATH: dir + delimiter + process.env.PATH },
      encoding: "utf8",
    });
    const said = stdout
      .trim()
      .split("\n")
      .map((l) => JSON.parse(l));
    const events = said.flatMap((s) => s.emit ?? []);
    return { ...said.at(-1), events, asked: readFileSync(join(dir, "asked"), "utf8").trim().split("\n") };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
const checks = (list, seconds = 600, runs = []) => ({
  "pr list": [PR],
  "pr view": { statusCheckRollup: list, updatedAt: new Date(Date.now() - seconds * 1000).toISOString() },
  "run list": runs,
});
const ok = { name: "test", conclusion: "SUCCESS" };

test("checks that have not shown up yet are waited for", () => {
  assert.equal(ask("run:checks", checks([], 3), { config: { none_ok: true } }).wait.seconds, 20);
  assert.deepEqual(ask("run:checks", checks([], 200), { config: { none_ok: true } }).result.output, { passed: 0 });
  assert.equal(ask("run:checks", checks([], 200), { config: { none_ok: false } }).wait.seconds, 60);
});
test("every check has to pass, those that start later as well", () => {
  assert.equal(ask("run:checks", checks([ok, { name: "lint", status: "IN_PROGRESS" }])).wait.seconds, 30);
  assert.equal(ask("run:checks", checks([ok], 600, [{ status: "in_progress" }])).wait.seconds, 20);
  assert.deepEqual(ask("run:checks", checks([ok], 600, [{ status: "completed" }])).result.output, { passed: 1 });
  assert.match(ask("run:checks", checks([ok, { name: "lint", conclusion: "FAILURE" }])).error.message, /lint/);
});
test("a check that never ran is not the fault of the code", () => {
  const link = "https://github.com/a/b/actions/runs/1/job/5",
    lint = { name: "lint", conclusion: "FAILURE", detailsUrl: link };
  const job = (steps) => ({ "api repos/{owner}/{repo}/actions/jobs/5": { steps }, "run view": "" });
  for (const said of [
    { ...checks([ok, { ...lint, conclusion: "CANCELLED" }]), ...job([]) },
    { ...checks([ok, lint]), ...job([]) },
    checks([{ name: "lint", conclusion: "STARTUP_FAILURE", detailsUrl: link }]),
  ]) {
    const { wait } = ask("run:checks", said);
    assert.equal(wait?.reason, `GitHub did not run lint. Run it again there: ${link}`);
    assert.equal(wait.person, true);
  }
  // A test that hangs until its time is up is stopped by GitHub too, after some steps.
  const hung = { ...checks([{ ...lint, conclusion: "CANCELLED" }]), ...job([{ name: "test" }]) };
  assert.match(ask("run:checks", hung).error.message, /These checks failed:\n- lint/);
  // One that did run is told to the agent, and those that were stopped because of it are not.
  const both = { ...checks([lint, { name: "e2e", conclusion: "CANCELLED" }]), ...job([{ name: "test" }]) };
  const { error } = ask("run:checks", both);
  assert.match(error.message, /These checks failed:\n- lint/);
  assert.ok(!error.message.includes("e2e"), error.message);
});
test("a check that ran again counts with its newest result", () => {
  const at = (minute, more) => ({
    name: "test",
    workflowName: "CI",
    startedAt: `2026-01-01T00:0${minute}:00Z`,
    ...more,
  });
  const failed = at(1, { conclusion: "FAILURE" });
  assert.deepEqual(ask("run:checks", checks([at(2, ok), failed])).result.output, { passed: 1 });
  assert.equal(ask("run:checks", checks([failed, at(2, { status: "IN_PROGRESS" })])).wait.seconds, 30);
  assert.match(ask("run:checks", checks([at(1, ok), at(2, { conclusion: "FAILURE" })])).error.message, /failed/);
});
test("only the approved commit is merged", () => {
  const said = { "pr list": [PR], "pr merge": "", "pr view": { state: "MERGED" } };
  const config = { method: "squash" };
  const merged = ask("run:merge", said, { config, run: { sha: "bbb", approved: "aaa" } });
  assert.ok(
    merged.asked.some((a) => a.includes("pr merge 7 --squash --match-head-commit aaa")),
    merged.asked.join("\n"),
  );
  const moved = ask("run:merge", said, { config, run: { sha: "aaa", approved: "ccc" } });
  assert.match(moved.error.message, /not approved/);
  assert.ok(!moved.asked.some((a) => a.startsWith("pr merge")));
});
test("one that was merged with other commits is no success", () => {
  const list = { "pr list": [{ ...PR, state: "MERGED" }] };
  assert.equal(ask("run:merge", list, { run: { approved: "aaa" } }).result.output.merged, true);
  assert.match(ask("run:merge", list, { run: { approved: "bbb" } }).error.message, /merged with commits/);
});
test("only a pull request into the base branch is this run's", () => {
  const { asked } = ask("run:checks", checks([ok]), { run: { base: "main" } });
  assert.ok(asked[0].includes("--head weir/1 --base main"), asked[0]);
});
test("an issue has the same id however often it is edited", () => {
  const config = { repo: "a/b", label: "weir" };
  const seen = ["first", "edited"].map((title) => {
    const r = ask("poll:issue", { "issue list": [{ number: 3, title, body: "", url: "u" }] }, { config });
    return r.events.map((e) => [e.id, e.data.title]);
  });
  assert.deepEqual(seen, [[["a/b#3", "first"]], [["a/b#3", "edited"]]]);
});
test("a pull request that conflicts is not waited for", () => {
  const list = { ...checks([]), "pr list": [{ ...PR, mergeStateStatus: "DIRTY" }] };
  assert.match(ask("run:checks", list).error.message, /conflicts with/);
  assert.match(ask("run:merge", list, { run: { approved: "aaa", base: "main" } }).error.message, /conflicts with main/);
});
test("the text of a pull request is handed over and lies in no file", () => {
  const git = (dir, ...args) => spawnSync("git", ["-C", dir, ...args], { encoding: "utf8" });
  const prepare = (dir) => {
    git(dir, "init", "-q", "-b", "main");
    git(dir, "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "first");
    git(dir, "init", "-q", "--bare", "far.git");
    git(dir, "remote", "add", "origin", join(dir, "far.git"));
  };
  const run = { base: "main", title: "A title" };
  const said = { "pr list": [PR], "pr edit": "" };
  const r = ask("run:pr", said, { config: { draft: true }, run, prepare, report: "## What changed\n\nA lot" });
  assert.deepEqual(r.result.output, { number: 7, url: PR.url });
  assert.ok(r.asked.includes("pr edit 7 --title A title --body-file -"), r.asked.join("\n"));
  assert.ok(r.asked.includes("body: ## What changed||A lot||---|Made with Weir|"), r.asked.join("\n"));
});
test("the way to merge cannot be another option", () => {
  const said = { "pr list": [PR], "pr merge": "" };
  const r = ask("run:merge", said, { config: { method: "admin" }, run: { sha: "aaa", approved: "aaa" } });
  assert.match(r.error.message, /squash, merge or rebase/);
});
