// @ts-check
import { command, ending, push, start, Wait } from "./weir.mjs";

const gh = (args, cwd, input) =>
  command("gh", args, { cwd, input, env: { GH_PROMPT_DISABLED: "1" } }).catch((error) => {
    if (/gh auth login|authentication/i.test(error.message))
      throw new Error("GitHub needs a sign-in. Run `gh auth login` in a terminal");
    throw error;
  });
const PR = "number,url,state,isDraft,headRefOid,mergeStateStatus,reviewDecision";
/** The newest pull request of a run. Somebody can want its branch in another place as well. */
const find = async ({ dir, branch, base }) => {
  const about = ["--head", branch, "--base", base, "--state", "all", "--limit", "1", "--json", PR];
  return JSON.parse(await gh(["pr", "list", ...about], dir))[0];
};

/** GitHub starts no checks for such a pull request, so waiting for them would never end. */
const unlessItConflicts = (pr, base) => {
  if (pr.mergeStateStatus === "DIRTY")
    throw new Error(`the pull request conflicts with ${base}. Doing the step that writes the code again brings it in`);
};

/** The end of what a job of GitHub Actions printed where it failed: enough to see what is wrong with the code. */
const printed = async (check, dir) => {
  const [, job] = /\/job\/(\d+)/.exec(check.detailsUrl ?? "") ?? [];
  if (!job) return "";
  const log = await gh(["run", "view", "--job", job, "--log-failed"], dir).catch(() => "");
  // Each line begins with the job, the step and the time.
  return ending(log.replace(/^[^\t\n]*\t[^\t\n]*\t\S+Z ?/gm, ""));
};

/**
 * Whether a check ended without having looked at the code: no machine was free for it, or it was stopped before it
 * began. One that was stopped in the middle can be a test that hangs, and that is for the agent.
 */
const neverRan = async (check, dir) => {
  if (["STARTUP_FAILURE", "STALE"].includes(result(check))) return true;
  const [, job] = /\/job\/(\d+)/.exec(check.detailsUrl ?? "") ?? [];
  if (!job) return result(check) === "CANCELLED";
  const said = await gh(["api", `repos/{owner}/{repo}/actions/jobs/${job}`], dir)
    .then(JSON.parse)
    .catch(() => null);
  return said?.steps?.length === 0;
};
const result = (check) => (check.conclusion || check.state || check.status || "").toUpperCase();

/** @type {import("./weir.mjs").Trigger} */
const issue = {
  async poll({ config, emit }) {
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
        "1000",
        "--json",
        "number,title,body,url",
      ]),
    );
    // One run for each issue, however often it is edited or commented on.
    for (const i of list) emit({ id: `${config.repo}#${i.number}`, data: i });
  },
};

/** @type {import("./weir.mjs").Host["pr"]} */
const pr = async ({ config, run, report, dry_run, log }) => {
  if (!run.dir) throw new Error("this pipeline has no repository");
  const title = config.title || run.title;
  if (dry_run)
    return {
      output: {
        number: 0,
        url: "",
        would_open: { title, branch: run.branch, base: run.base },
      },
    };
  log(`Pushing ${run.branch}`);
  await push(run);
  // Handed over and not put into a file, where a command of an agent could change it on the way.
  const body = `${report}\n\n---\nMade with Weir\n`;
  let pr = await find(run);
  if (pr && pr.state === "OPEN") {
    log(`Updating pull request ${pr.number}`);
    await gh(["pr", "edit", String(pr.number), "--title", title, "--body-file", "-"], run.dir, body);
  } else {
    const about = ["--head", run.branch, "--base", run.base, "--title", title, "--body-file", "-"];
    await gh(["pr", "create", ...about, ...(config.draft ? ["--draft"] : [])], run.dir, body);
    pr = await find(run);
  }
  log(pr.url);
  return { output: { number: pr.number, url: pr.url } };
};

/** @type {import("./weir.mjs").Host["checks"]} */
const checks = async ({ config, run, dry_run }) => {
  if (dry_run) return { output: { passed: 0 } };
  const pr = await find(run);
  if (!pr) throw new Error("there is no pull request for this branch yet");
  if (pr.state === "CLOSED") throw new Error("the pull request was closed on GitHub");
  unlessItConflicts(pr, run.base);
  const { statusCheckRollup: rollup, updatedAt } = JSON.parse(
    await gh(["pr", "view", String(pr.number), "--json", "statusCheckRollup,updatedAt"], run.dir),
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
  const FAILED = ["FAILURE", "ERROR", "CANCELLED", "TIMED_OUT", "ACTION_REQUIRED", "STARTUP_FAILURE", "STALE"];
  const red = all.filter((c) => FAILED.includes(result(c))),
    idle = await Promise.all(red.map((c) => neverRan(c, run.dir))),
    bad = red.filter((_, i) => !idle[i]);
  // An agent would look for a mistake in code that nothing has looked at. Somebody has to start these again.
  if (red.length && !bad.length) {
    const [first] = red;
    return new Wait(
      120,
      `GitHub did not run ${first.name || first.context}. Run it again there: ${first.detailsUrl || first.targetUrl || pr.url}`,
      { person: true },
    );
  }
  if (bad.length) {
    const said = await Promise.all(
      bad.slice(0, 5).map(async (c) => {
        const log = await printed(c, run.dir);
        return `- ${c.name || c.context} ${c.detailsUrl || c.targetUrl || ""}${log && `\n\n\`\`\`\n${log}\n\`\`\``}`;
      }),
    );
    throw new Error(`These checks failed:\n${said.join("\n\n")}`);
  }
  const open = all.filter((c) => !["SUCCESS", "NEUTRAL", "SKIPPED"].includes(result(c)));
  if (open.length) return new Wait(30, `${open.length} of ${all.length} checks are still running`);
  // A job that waits for another one is not listed before its turn, but its workflow is still running.
  const runs = await gh(["run", "list", "--commit", pr.headRefOid, "--limit", "50", "--json", "status"], run.dir)
    .then(JSON.parse)
    .catch(() => []);
  if (runs.some((x) => x.status !== "completed")) return new Wait(20, "A workflow has more jobs to start");
  return { output: { passed: all.length } };
};

/** @type {import("./weir.mjs").Host["merge"]} */
const merge = async ({ config, run, dry_run, log }) => {
  // What was approved, even if the decisions were written into the plan after that.
  const sha = run.approved ?? run.sha;
  if (dry_run) return { output: { merged: false, url: "", would_merge: sha } };
  const pr = await find(run);
  if (!pr) throw new Error("there is no pull request for this branch");
  if (pr.state === "MERGED" && pr.headRefOid !== sha)
    throw new Error("the pull request was merged with commits that were not approved here");
  if (pr.state === "MERGED") return { output: { merged: true, url: pr.url } };
  if (pr.state !== "OPEN") throw new Error("the pull request was closed on GitHub");
  if (pr.headRefOid !== sha) throw new Error("the pull request has commits that were not approved here");
  unlessItConflicts(pr, run.base);
  if (pr.isDraft) await gh(["pr", "ready", String(pr.number)], run.dir);
  if (pr.reviewDecision === "REVIEW_REQUIRED") return new Wait(300, "Waiting for a review on GitHub", { person: true });
  if (pr.reviewDecision === "CHANGES_REQUESTED") throw new Error("a reviewer asked for changes on GitHub");
  if (!["squash", "merge", "rebase"].includes(config.method))
    throw new Error("the way to merge is squash, merge or rebase");
  try {
    // GitHub refuses when the branch has moved past the approved commit.
    await gh(["pr", "merge", String(pr.number), `--${config.method}`, "--match-head-commit", sha], run.dir);
  } catch (error) {
    if (/review|not mergeable: the base branch policy|protected branch/i.test(error.message))
      return new Wait(300, `GitHub is holding the merge: ${error.message.split("\n")[0]}`, { person: true });
    throw error;
  }
  log("Merged");
  return { output: { merged: true, url: pr.url } };
};

start({ triggers: { issue }, host: { pr, checks, merge } });
