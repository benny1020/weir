import { execFile } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { extension, retry, Wait } from "./weir.mjs";

/** Always an argument list, never a shell, so a title cannot become a command. */
const run = (command, args, cwd) =>
  new Promise((resolve, reject) => {
    execFile(
      command,
      args,
      {
        cwd,
        maxBuffer: 20e6,
        env: {
          ...process.env,
          GH_PROMPT_DISABLED: "1",
          GIT_TERMINAL_PROMPT: "0",
        },
      },
      (error, stdout, stderr) => {
        if (!error) return resolve(stdout.trim());
        if (error.code === "ENOENT") return reject(new Error(`${command} is not installed`));
        const text = (stderr || error.message).trim();
        if (/gh auth login|authentication/i.test(text))
          return reject(new Error("GitHub needs a sign-in. Run: gh auth login"));
        reject(/timeout|timed out|connection|could not resolve|502|503/i.test(text) ? retry(text) : new Error(text));
      },
    );
  });
const gh = (args, cwd) => run("gh", args, cwd);
const PR = "number,url,state,isDraft,headRefOid,mergeStateStatus,reviewDecision";
const find = async (dir, branch) =>
  JSON.parse(await gh(["pr", "list", "--head", branch, "--state", "all", "--limit", "1", "--json", PR], dir))[0];

/** GitHub starts no checks for such a pull request, so waiting for them would never end. */
const unlessItConflicts = (pr, base) => {
  if (pr.mergeStateStatus === "DIRTY")
    throw new Error(`the pull request conflicts with ${base}. Doing the step that writes the code again brings it in`);
};

extension({
  async "poll:issue"({ config, emit }) {
    const list = JSON.parse(
      await gh([
        "issue",
        "list",
        "--repo",
        config.repo,
        "--label",
        config.label,
        "--state",
        "open",
        "--limit",
        "50",
        "--json",
        "number,title,body,url",
      ]),
    );
    // One run for each issue, however often it is edited or commented on.
    for (const issue of list) emit({ id: `${config.repo}#${issue.number}`, data: issue });
    return {};
  },

  async "run:pr"({ config, run: r, report, dry_run, log }) {
    if (!r.dir) throw new Error("this pipeline has no repository");
    const title = config.title || r.title;
    if (dry_run)
      return {
        output: {
          number: 0,
          url: "",
          would_open: { title, branch: r.branch, base: r.base },
        },
      };
    log(`Pushing ${r.branch}`);
    // The branch belongs to this run alone. A rerun may replace what an earlier attempt pushed, and nothing else. After
    // a merge GitHub may have deleted it, and then it has to be still gone.
    const branch = `refs/heads/${r.branch}`,
      there = await run("git", ["ls-remote", "--heads", "--", "origin", branch], r.dir);
    await run(
      "git",
      [
        "-c",
        "core.hooksPath=/dev/null",
        "push",
        there ? "--force-with-lease" : `--force-with-lease=${branch}:`,
        "--quiet",
        "--",
        "origin",
        `HEAD:${branch}`,
      ],
      r.dir,
    );
    const folder = await mkdtemp(join(tmpdir(), "weir-pr-"));
    try {
      const file = join(folder, "body.md");
      await writeFile(file, `${report}\n\n---\nMade with Weir\n`);
      let pr = await find(r.dir, r.branch);
      if (pr && pr.state === "OPEN") {
        log(`Updating pull request ${pr.number}`);
        await gh(["pr", "edit", String(pr.number), "--title", title, "--body-file", file], r.dir);
      } else {
        await gh(
          [
            "pr",
            "create",
            "--head",
            r.branch,
            "--base",
            r.base,
            "--title",
            title,
            "--body-file",
            file,
            ...(config.draft ? ["--draft"] : []),
          ],
          r.dir,
        );
        pr = await find(r.dir, r.branch);
      }
      log(pr.url);
      return { output: { number: pr.number, url: pr.url } };
    } finally {
      await rm(folder, { recursive: true, force: true });
    }
  },

  async "run:checks"({ config, run: r, dry_run }) {
    if (dry_run) return { output: {} };
    const pr = await find(r.dir, r.branch);
    if (!pr) throw new Error("there is no pull request for this branch yet");
    unlessItConflicts(pr, r.base);
    const { statusCheckRollup: rollup, updatedAt } = JSON.parse(
      await gh(["pr", "view", String(pr.number), "--json", "statusCheckRollup,updatedAt"], r.dir),
    );
    // A check that ran again is listed twice. Only its newest result counts, as on GitHub itself.
    const newest = new Map();
    for (const c of rollup.sort((a, b) => (a.startedAt ?? "").localeCompare(b.startedAt ?? "")))
      newest.set(`${c.workflowName ?? ""}/${c.name ?? c.context}`, c);
    const all = [...newest.values()];
    if (!all.length) {
      // GitHub needs a moment after a push before the first check shows up.
      if (Date.now() - Date.parse(updatedAt) < 90_000) return new Wait(20, "Giving the checks time to start");
      if (config.none_ok) return { output: { passed: 0 } };
      return new Wait(60, "No checks have started yet");
    }
    const state = (c) => (c.conclusion || c.state || c.status || "").toUpperCase();
    const bad = all.filter((c) => ["FAILURE", "ERROR", "CANCELLED", "TIMED_OUT", "ACTION_REQUIRED"].includes(state(c)));
    if (bad.length)
      throw new Error(
        `These checks failed:\n${bad.map((c) => `- ${c.name || c.context} ${c.detailsUrl || c.targetUrl || ""}`).join("\n")}`,
      );
    const open = all.filter((c) => !["SUCCESS", "NEUTRAL", "SKIPPED"].includes(state(c)));
    if (open.length) return new Wait(30, `${open.length} of ${all.length} checks are still running`);
    // A job that waits for another one is not listed before its turn, but its workflow is still running.
    const runs = await gh(["run", "list", "--commit", pr.headRefOid, "--limit", "50", "--json", "status"], r.dir)
      .then(JSON.parse)
      .catch(() => []);
    if (runs.some((x) => x.status !== "completed")) return new Wait(20, "A workflow has more jobs to start");
    return { output: { passed: all.length } };
  },

  async "run:merge"({ config, run: r, dry_run, log }) {
    // What was approved, even if the decisions were written into the plan after that.
    const sha = r.approved ?? r.sha;
    if (dry_run) return { output: { would_merge: sha } };
    const pr = await find(r.dir, r.branch);
    if (!pr) throw new Error("there is no pull request for this branch");
    if (pr.state === "MERGED") return { output: { merged: true, url: pr.url } };
    if (pr.state !== "OPEN") throw new Error("the pull request was closed on GitHub");
    if (pr.headRefOid !== sha) throw new Error("the pull request has commits that were not approved here");
    unlessItConflicts(pr, r.base);
    if (pr.isDraft) await gh(["pr", "ready", String(pr.number)], r.dir);
    if (pr.reviewDecision === "REVIEW_REQUIRED") return new Wait(300, "Waiting for a review on GitHub");
    if (pr.reviewDecision === "CHANGES_REQUESTED") throw new Error("a reviewer asked for changes on GitHub");
    try {
      // GitHub refuses when the branch has moved past the approved commit.
      await gh(["pr", "merge", String(pr.number), `--${config.method}`, "--match-head-commit", sha], r.dir);
    } catch (error) {
      if (/review|not mergeable: the base branch policy|protected branch/i.test(error.message))
        return new Wait(300, "GitHub is holding the merge: " + error.message.split("\n")[0]);
      throw error;
    }
    log("Merged");
    return { output: { merged: true, url: pr.url } };
  },
});
