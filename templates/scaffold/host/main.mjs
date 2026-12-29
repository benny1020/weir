// @ts-check
import { http, push, start, Wait } from "./weir.mjs";

/** Asks the service. Change the path and the header to what it expects. */
const ask = ({ settings, secrets }, path, options = {}) =>
  http(`${settings.url}/api${path}`, { ...options, headers: { authorization: `Bearer ${secrets.API_TOKEN}` } });

/** @type {import("./weir.mjs").Host} */
const host = {
  // Push the branch of the run and open a pull request, or update the one that is there.
  async pr(call) {
    const { config, run, report, dry_run } = call;
    const title = config.title || run.title;
    if (dry_run) return { output: { number: 0, url: "", would_open: { title } } };
    await push(run);
    const json = { title, body: report, from: run.branch, into: run.base, draft: config.draft };
    const pr = await ask(call, "/pulls", { json });
    return { output: { number: pr.number, url: pr.url } };
  },
  // Go on once every check has passed. Throw when one has failed: its text goes back to the step that wrote the code.
  async checks(call) {
    if (call.dry_run) return { output: { passed: 0 } };
    const { state, passed } = await ask(call, `/checks?branch=${encodeURIComponent(call.run.branch ?? "")}`);
    if (state === "failed") throw new Error("the checks failed");
    if (state !== "passed") return new Wait(30, "The checks are still running");
    return { output: { passed } };
  },
  // Merge the commit that a person approved into the base branch, and no other.
  async merge(call) {
    const { run, config, dry_run } = call,
      sha = run.approved ?? run.sha;
    if (dry_run) return { output: { merged: false, url: "", would_merge: sha } };
    const pr = await ask(call, "/merge", { json: { from: run.branch, into: run.base, sha, method: config.method } });
    return { output: { merged: true, url: pr.url } };
  },
};

start({ host });
