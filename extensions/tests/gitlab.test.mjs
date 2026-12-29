// The GitLab extension against a stand-in server that takes pushes and answers like GitLab.
import assert from "node:assert/strict";
import { execFile, execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { gitlab, TOKEN } from "../../scripts/tools/gitlab.mjs";
import { fileURLToPath } from "node:url";

const main = fileURLToPath(new URL("../gitlab/main.mjs", import.meta.url));

/** A checkout with a branch of a run, and a GitLab it came from. */
async function desk(change) {
  const dir = mkdtempSync(join(tmpdir(), "weir-gitlab-")),
    repo = join(dir, "repo");
  const git = (...args) =>
    execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args])
      .toString()
      .trim();
  execFileSync("git", ["init", "-q", "-b", "main", repo]);
  writeFileSync(join(repo, "a.txt"), "one\n");
  git("add", "-A");
  git("commit", "-q", "-m", "first");
  const hub = await gitlab(dir, repo, { change });
  const commit = (text) => {
    writeFileSync(join(repo, "a.txt"), text);
    git("commit", "-q", "-a", "-m", text.trim());
    return git("rev-parse", "HEAD");
  };
  git("checkout", "-q", "-b", "weir/1");
  const about = { title: "Add a reason", branch: "weir/1", base: "main", dir: repo, sha: commit("two\n") };
  const ask = (method, { config = {}, run = {}, token = TOKEN, settings = hub.settings, context = {} } = {}) =>
    new Promise((resolve) => {
      const secrets = token ? { GITLAB_TOKEN: token } : {},
        whole = { none_ok: true, draft: true, method: "squash", ...config };
      const params = {
        config: whole,
        settings,
        secrets,
        run: { ...about, ...run },
        report: "What was done",
        context: { waited: 0, ...context },
      };
      const p = spawn(process.execPath, [main], { stdio: ["pipe", "pipe", "inherit"] });
      let out = "";
      p.stdout.on("data", (d) => (out += d));
      p.on("close", () => {
        const said = out
          .trim()
          .split("\n")
          .map((l) => JSON.parse(l));
        resolve({ ...said.at(-1), events: said.flatMap((s) => s.emit ?? []) });
      });
      p.stdin.end(`${JSON.stringify({ id: 1, method, params })}\n`);
    });
  const push = (what) => promisify(execFile)("git", ["-C", repo, "push", "-q", "origin", what]);
  const close = async () => {
    await hub.close();
    rmSync(dir, { recursive: true, force: true });
  };
  return { hub, ask, commit, git, push, about, close };
}
const using = (name, run, change) =>
  test(name, async () => {
    const d = await desk(change);
    try {
      await run(d);
    } finally {
      await d.close();
    }
  });

using("a branch is pushed, opened as a draft, checked and merged", async ({ hub, ask, commit }) => {
  const opened = await ask("run:pr");
  assert.deepEqual(opened.result?.output, { number: 1, url: `${hub.address}/-/merge_requests/1` }, opened.error);
  const [mr] = hub.state.mrs;
  assert.equal(mr.title, "Draft: Add a reason");
  assert.match(mr.description, /^What was done\n\n---\nMade with Weir/);
  // Doing the step again keeps to the same one.
  const sha = commit("three\n");
  assert.equal((await ask("run:pr", { config: { title: "Another title" } })).result.output.number, 1);
  assert.deepEqual([mr.title, hub.state.mrs.length], ["Draft: Another title", 1]);
  assert.deepEqual((await ask("run:checks")).result.output, { passed: 1 });

  const early = await ask("run:merge", { run: { approved: "another" } });
  assert.match(early.error.message, /not approved here/);
  assert.equal((await ask("run:merge", { run: { approved: sha } })).result.output.merged, true);
  assert.equal(hub.show("main:a.txt"), "three");
  assert.equal(mr.title, "Another title", "it is no draft any more");
  // Asked again after the app was closed in between, it knows that it is done.
  assert.equal((await ask("run:merge", { run: { approved: sha } })).result.output.merged, true);
});
using("a job that fails is told with what it printed", async ({ hub, ask }) => {
  hub.fail(1);
  await ask("run:pr");
  const { error } = await ask("run:checks");
  assert.match(error.message, /These jobs failed:\n- build .*\n\n```\nexpected 3, got 4\n```/);
});
using("a job that no runner has run is not the fault of the code", async ({ hub, ask }) => {
  hub.fail(1);
  await ask("run:pr");
  for (const reason of ["runner_system_failure", "stuck_pending_no_matching_runners", "ci_quota_exceeded"]) {
    hub.state.reason = reason;
    const { wait } = await ask("run:checks");
    assert.match(wait.reason, /could not run build\. Run it again there/);
    assert.equal(wait.person, true);
  }
  for (const reason of ["script_failure", "job_execution_timeout", undefined]) {
    hub.state.reason = reason;
    assert.match((await ask("run:checks")).error.message, /These jobs failed/, reason);
  }
});
using(
  "only the pipeline of the newest commit counts",
  async ({ ask }) => {
    await ask("run:pr");
    assert.match((await ask("run:checks")).wait.reason, /time to start/);
  },
  (mr) => ({ ...mr, updated_at: new Date().toISOString(), head_pipeline: { ...mr.head_pipeline, sha: "old" } }),
);

using(
  "a pipeline of an earlier commit does not let the new one through",
  async ({ ask }) => {
    await ask("run:pr");
    const first = await ask("run:checks");
    assert.match(first.wait?.reason ?? JSON.stringify(first), /for this commit yet/);
    assert.equal(first.wait.person, false);
    assert.equal((await ask("run:checks", { context: { waited: 700 } })).wait.person, true);
  },
  (mr) => ({ ...mr, head_pipeline: { ...mr.head_pipeline, sha: "old", status: "failed" } }),
);
using("a merge that GitLab refuses does not wait for ever", async ({ hub, ask, about }) => {
  await ask("run:pr");
  const merge = (waited) => ask("run:merge", { run: { approved: about.sha }, context: { waited } });
  hub.state.refuse = 405;
  assert.equal((await merge(0)).wait.seconds, 30);
  assert.match((await merge(700)).error.message, /refuses to merge/);
  hub.state.refuse = 422;
  assert.match((await merge(0)).error.message, /refuses to merge/);
});
using("one that was merged with other commits is no success", async ({ hub, ask, about }) => {
  await ask("run:pr");
  Object.assign(hub.state.mrs[0], { state: "merged", merged: about.sha });
  assert.match((await ask("run:merge", { run: { approved: "another" } })).error.message, /merged with commits/);
  assert.equal((await ask("run:merge", { run: { approved: about.sha } })).result.output.merged, true);
});
using("a merge request that was closed is not waited for", async ({ hub, ask }) => {
  await ask("run:pr");
  hub.state.mrs[0].state = "closed";
  assert.match((await ask("run:checks")).error.message, /was closed on GitLab/);
});

let merged;
using(
  "a pipeline for the merged result belongs to its commit",
  async ({ ask, git, push, about }) => {
    await ask("run:pr");
    const tree = git("rev-parse", "HEAD^{tree}");
    merged = git("commit-tree", tree, "-p", "main", "-p", about.sha, "-m", "merged result");
    await push(`${merged}:refs/merge-requests/1/merge`);
    assert.deepEqual((await ask("run:checks")).result.output, { passed: 1 });
  },
  (mr) => ({ ...mr, head_pipeline: { ...mr.head_pipeline, sha: merged, ref: "refs/merge-requests/1/merge" } }),
);

using(
  "a project without pipelines goes on, or waits",
  async ({ ask }) => {
    await ask("run:pr");
    assert.deepEqual((await ask("run:checks")).result.output, { passed: 0 });
    assert.equal((await ask("run:checks", { config: { none_ok: false } })).wait.seconds, 60);
  },
  (mr) => ({ ...mr, head_pipeline: null }),
);

let status = "";
using(
  "what holds a merge is waited for or said",
  async ({ ask, about }) => {
    await ask("run:pr");
    const merge = () => ask("run:merge", { run: { approved: about.sha } });
    for (const [is, want] of [
      ["not_approved", /approval on GitLab/],
      ["discussions_not_resolved", /open threads/],
      ["checking", /checking whether/],
      ["security_policy_violations", /security policy violations/],
    ]) {
      status = is;
      assert.match((await merge()).wait.reason, want);
    }
    for (const [is, want] of [
      ["need_rebase", /main has moved on/],
      ["conflict", /conflicts with main/],
      ["requested_changes", /asked for changes/],
    ]) {
      status = is;
      assert.match((await merge()).error.message, want);
    }
  },
  (mr) => ({ ...mr, detailed_merge_status: status || mr.detailed_merge_status }),
);

using("a token that is missing, wrong or for another server is told apart", async ({ hub, ask }) => {
  assert.match((await ask("run:pr", { token: "" })).error.message, /save GITLAB_TOKEN/);
  assert.match((await ask("run:pr", { token: "old" })).error.message, /does not accept GITLAB_TOKEN/);
  assert.deepEqual(hub.state.mrs, []);
  const elsewhere = await ask("run:pr", { settings: { url: "http://gitlab.example.com@127.0.0.1" } });
  assert.match(elsewhere.error.message, /no name and no password/);
});
using("the token of one GitLab is not sent to another one", async ({ hub, ask }) => {
  // The address that comes with the extension, although the repository is on another server.
  const said = await ask("run:merge", { settings: { url: "https://gitlab.com" } });
  assert.match(said.error.message, /this repository is at 127.0.0.1, and the GitLab in the settings is gitlab.com/);
  assert.deepEqual(hub.state.asked, []);
});
using("every open issue with the label is an event, however many there are", async ({ hub, ask }) => {
  hub.state.issues = Array.from({ length: 130 }, (_, i) => ({
    iid: i + 1,
    title: `Issue ${i + 1}`,
    description: null,
    labels: ["weir"],
    web_url: "u",
  }));
  const said = await ask("poll:issue", { config: { project: "acme/platform/shop", label: "weir" } });
  assert.equal(said.events.length, 130, said.error?.message);
  assert.deepEqual(said.events[0], {
    id: "acme/platform/shop#1",
    data: { number: 1, title: "Issue 1", body: "", url: "u" },
  });
});
