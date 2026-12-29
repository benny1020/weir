// @ts-check
import { connect, every, newest, pipeline, printed, project } from "./gitlab.mjs";
import { push, start, Wait } from "./weir.mjs";

/** @type {import("./weir.mjs").Trigger} */
const issue = {
  async poll({ config, settings, secrets, emit }) {
    const ask = connect({ settings, secrets });
    const about = `state=opened&labels=${encodeURIComponent(config.label)}`;
    // One run for each issue, however often it is edited or commented on.
    for (const i of await every(ask, `/projects/${encodeURIComponent(config.project)}/issues?${about}`))
      emit({
        id: `${config.project}#${i.iid}`,
        data: { number: i.iid, title: i.title, body: i.description ?? "", url: i.web_url },
      });
  },
};

const conflict = (base) =>
  new Error(`the merge request conflicts with ${base}. Doing the step that writes the code again brings it in`);
const DRAFT = /^\s*(\[draft\]|\(draft\)|draft:)\s*/i;

/** @type {import("./weir.mjs").Host["pr"]} */
const pr = async ({ config, settings, secrets, run, report, dry_run, log }) => {
  if (!run.dir) throw new Error("this pipeline has no repository");
  const title = config.title || run.title;
  if (dry_run) {
    const would_open = { title, branch: run.branch, base: run.base };
    return { output: { number: 0, url: "", would_open } };
  }
  const ask = connect({ settings, secrets }),
    at = await project(ask, settings, run.dir),
    requests = `/projects/${at.id}/merge_requests`;
  log(`Pushing ${run.branch}`);
  await push(run);
  const description = `${report}\n\n---\nMade with Weir\n`,
    there = await newest(ask, at, run);
  if (there?.state === "locked") return new Wait(5, "GitLab is merging it");
  let mr;
  if (there?.state === "opened") {
    log(`Updating merge request !${there.iid}`);
    const json = { title: there.draft ? `Draft: ${title}` : title, description };
    mr = await ask(`${requests}/${there.iid}`, { method: "PUT", json });
  } else {
    const json = { source_branch: run.branch, target_branch: run.base, description };
    mr = await ask(requests, { json: { ...json, title: config.draft ? `Draft: ${title}` : title } });
  }
  log(mr.web_url);
  return { output: { number: mr.iid, url: mr.web_url } };
};

/** Reasons for a job to fail that lie with GitLab and its runners. A script that failed or took too long is not here. */
const NOT_THE_CODE =
  /^(runner_|stuck_|scheduler_|api_failure|data_integrity_failure|no_matching_runner|ci_quota_exceeded|builds_disabled|job_router_failure)/;

/** @type {import("./weir.mjs").Host["checks"]} */
const checks = async ({ config, settings, secrets, run, context, dry_run }) => {
  if (dry_run) return { output: { passed: 0 } };
  const ask = connect({ settings, secrets }),
    at = await project(ask, settings, run.dir),
    mr = await newest(ask, at, run);
  if (!mr) throw new Error("there is no merge request for this branch yet");
  if (mr.state === "closed") throw new Error("the merge request was closed on GitLab");
  if (mr.has_conflicts) throw conflict(run.base);
  // The merge request learns of a push a little later than the branch.
  const { commit } = await ask(`/projects/${at.id}/repository/branches/${encodeURIComponent(run.branch)}`);
  if (mr.sha !== commit.id) return new Wait(10, "GitLab is still taking in the new commit");
  const now = await pipeline(ask, at, mr);
  if (!now) {
    const pushed = Math.max(Date.parse(mr.updated_at) || 0, Date.parse(commit.committed_date) || 0);
    if (Date.now() - pushed < 90_000) return new Wait(15, "Giving the pipeline time to start");
    // One that ran on an earlier commit says that this project has pipelines, so none is not good enough.
    if (config.none_ok && !mr.head_pipeline) return { output: { passed: 0 } };
    return new Wait(60, "No pipeline has started for this commit yet", { person: context.waited > 600 });
  }
  if (now.status === "skipped") return { output: { passed: 0 } };
  if (now.status === "manual")
    return new Wait(300, `Somebody has to start a job on GitLab: ${now.web_url}`, { person: true });
  if (now.status === "canceled")
    return new Wait(120, `Somebody stopped the pipeline. Run it again on GitLab: ${now.web_url}`, { person: true });
  if (!["success", "failed"].includes(now.status))
    return new Wait(30, `The pipeline is ${now.status.replaceAll("_", " ")}`);
  const jobs = await every(ask, `/projects/${at.id}/pipelines/${now.id}/jobs`);
  if (now.status === "success") return { output: { passed: jobs.filter((j) => j.status === "success").length } };
  const red = jobs.filter((j) => j.status === "failed" && !j.allow_failure),
    bad = red.filter((j) => !NOT_THE_CODE.test(j.failure_reason ?? ""));
  // An agent would look for a mistake in code that nothing has looked at. Somebody has to start these again.
  if (red.length && !bad.length)
    return new Wait(120, `GitLab could not run ${red[0].name}. Run it again there: ${red[0].web_url}`, {
      person: true,
    });
  const said = await Promise.all(
    bad.slice(0, 5).map(async (j) => `- ${j.name} ${j.web_url}\n\n\`\`\`\n${await printed(ask, at, j)}\n\`\`\``),
  );
  throw new Error(`These jobs failed:\n${said.join("\n\n") || now.web_url}`);
};

/** What GitLab says while it is not done looking. */
const LOOKING = ["unchecked", "checking", "preparing", "approvals_syncing", "ci_still_running", "draft_status"];
const HELD = {
  not_approved: "Waiting for an approval on GitLab",
  discussions_not_resolved: "Waiting for the open threads on GitLab",
  ci_must_pass: "GitLab wants a pipeline that has passed",
};

/** @type {import("./weir.mjs").Host["merge"]} */
const merge = async ({ config, settings, secrets, run, context, dry_run, log }) => {
  // What was approved, even if the decisions were written into the plan after that.
  const sha = run.approved ?? run.sha;
  if (dry_run) return { output: { merged: false, url: "", would_merge: sha } };
  const ask = connect({ settings, secrets }),
    at = await project(ask, settings, run.dir);
  let mr = await newest(ask, at, run);
  if (!mr) throw new Error("there is no merge request for this branch");
  const url = mr.web_url,
    own = `/projects/${at.id}/merge_requests/${mr.iid}`;
  if (mr.state === "merged" && mr.sha !== sha)
    throw new Error("the merge request was merged with commits that were not approved here");
  if (mr.state === "merged") return { output: { merged: true, url } };
  if (mr.state === "locked") return new Wait(5, "GitLab is merging it");
  if (mr.state !== "opened") throw new Error("the merge request was closed on GitLab");
  if (mr.sha !== sha) throw new Error("the merge request has commits that were not approved here");
  if (mr.draft) mr = await ask(own, { method: "PUT", json: { title: mr.title.replace(DRAFT, "") } });
  // Before GitLab 15.6 there was only the shorter word.
  const status = mr.detailed_merge_status ?? (mr.merge_status === "can_be_merged" ? "mergeable" : mr.merge_status);
  if (mr.has_conflicts || ["conflict", "cannot_be_merged"].includes(status)) throw conflict(run.base);
  if (status === "need_rebase")
    throw new Error(
      `${run.base} has moved on, and this project only merges what is based on it. Doing the step that writes the code again brings it in`,
    );
  if (status === "requested_changes") throw new Error("a reviewer asked for changes on GitLab");
  if (LOOKING.includes(status)) return new Wait(10, "GitLab is checking whether it can be merged");
  if (status !== "mergeable")
    return new Wait(300, HELD[status] ?? `GitLab is holding the merge: ${status.replaceAll("_", " ")}`, {
      person: true,
    });
  try {
    // GitLab refuses when the branch has moved past the approved commit.
    await ask(`${own}/merge`, { method: "PUT", json: { sha, squash: config.method === "squash" } });
  } catch (error) {
    if (error.status === 409) throw new Error("the merge request has commits that were not approved here");
    if (error.status === 401) throw new Error(`GITLAB_TOKEN may not merge into ${run.base}`);
    // It may need a moment after the last change. After that it means what it says.
    if (error.status === 405 && context.waited < 600) return new Wait(30, "GitLab does not merge it yet");
    if ([405, 422].includes(error.status)) throw new Error(`GitLab refuses to merge it: ${error.message}`);
    throw error;
  }
  log("Merged");
  return { output: { merged: true, url } };
};

start({ triggers: { issue }, host: { pr, checks, merge } });
