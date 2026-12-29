// What this extension asks of GitLab: https://docs.gitlab.com/api/
import { command, http } from "./weir.mjs";

/** Signed in to the GitLab in the settings, whichever that is. */
export function connect({ settings, secrets }) {
  if (!secrets.GITLAB_TOKEN) throw new Error("save GITLAB_TOKEN for the extension GitLab first");
  const root = `${settings.url.replace(/\/+$/, "")}/api/v4`;
  return async (path, options = {}) => {
    try {
      return await http(root + path, {
        ...options,
        headers: { ...options.headers, "private-token": secrets.GITLAB_TOKEN },
      });
    } catch (error) {
      if (error.status === 401) error.message = "GitLab does not accept GITLAB_TOKEN. It may have run out";
      if (error.status === 403)
        error.message = "GITLAB_TOKEN may not do this. It needs the scope `api` and the role Developer or higher";
      throw error;
    }
  };
}

/** Everything there is of a list, a hundred at a time. */
export async function every(ask, path) {
  const all = [];
  for (let page = 1; page <= 10; page++) {
    const some = await ask(`${path}${path.includes("?") ? "&" : "?"}per_page=100&page=${page}`);
    all.push(...some);
    if (some.length < 100) break;
  }
  return all;
}

/** `https://server/a/b.git`, `ssh://git@server:22/a/b` or `git@server:a/b.git`. */
function read(address = "") {
  const [, server, path] =
    /^\w+:\/\/(?:[^@/]*@)?([^/:]+)(?::\d+)?\/(.+)$/.exec(address) ?? /^(?:[^@/]*@)?([^/:]+):(.+)$/.exec(address) ?? [];
  return { server: server?.toLowerCase(), path: path?.replace(/\/+$/, "").replace(/\.git$/, "") };
}

/** The project that a checkout was cloned from. */
export async function project(ask, settings, dir) {
  const { server, path } = read(await command("git", ["remote", "get-url", "origin"], { cwd: dir }));
  if (!path) throw new Error("the `origin` of this repository is no address on a server");
  // GitLab may live in a folder of its server.
  const { hostname, pathname } = new URL(settings.url),
    below = `${pathname.replace(/^\/|\/$/g, "")}/`;
  const name = path.startsWith(below) ? path.slice(below.length) : path;
  const found = await ask(`/projects/${encodeURIComponent(name)}`).catch((error) => {
    if (error.status === 404)
      error.message = `the GitLab at ${hostname} has no project ${name}, or GITLAB_TOKEN may not see it`;
    throw error;
  });
  // The same name on another server is another project.
  const theirs = [hostname, read(found.http_url_to_repo).server, read(found.ssh_url_to_repo).server];
  if (!theirs.includes(server))
    throw new Error(`this repository is at ${server}, and the GitLab in the settings is ${hostname}`);
  return found;
}

/** The newest merge request of a branch, with everything there is to know about it. */
export async function newest(ask, { id }, branch) {
  const list = await ask(`/projects/${id}/merge_requests?state=all&source_branch=${encodeURIComponent(branch)}`);
  // Somebody else's fork can have a branch of the same name.
  const mr = list.find((m) => m.source_project_id === id);
  return mr && ask(`/projects/${id}/merge_requests/${mr.iid}`);
}

/** The pipeline for the commit that is there now, and not one from before the last push. */
export async function pipeline(ask, { id }, mr) {
  const now = mr.head_pipeline;
  if (!now || now.sha === mr.sha) return now;
  if (!/\/(merge|train)$/.test(now.ref)) return undefined;
  // It can also run on what the merge would give. That commit has this one as a parent.
  const commit = await ask(`/projects/${id}/repository/commits/${now.sha}`).catch(() => ({ parent_ids: [] }));
  return commit.parent_ids.includes(mr.sha) ? now : undefined;
}

/** The end of what a job printed, without colours: enough to see what is wrong with the code. */
export async function printed(ask, { id }, job) {
  const log = await ask(`/projects/${id}/jobs/${job.id}/trace`, { headers: { accept: "*/*" } }).catch(() => "");
  const plain = String(log)
    .replace(/\x1b\[[0-9;]*[A-Za-z]/g, "")
    .replace(/section_(start|end):\d+:\S+/g, "")
    .replace(/.*\r(?!\n)/g, "");
  return plain.trim().split("\n").slice(-40).join("\n");
}
