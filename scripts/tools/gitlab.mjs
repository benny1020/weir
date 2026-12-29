// A stand-in for a self-hosted GitLab: a server that takes pushes over HTTP and answers what Weir asks of its API.
// It lives in a folder of its server and its project is two groups deep, as self-hosted ones often are.
import { execFile, execFileSync, spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { promisify } from "node:util";

const PROJECT = "acme/platform/shop",
  ID = 9;
export const TOKEN = "glpat-of-the-test";

/** Gives `repo` an origin on a new server. `change(mr)` can alter what is said about a merge request. */
export async function gitlab(dir, repo, { change = (mr) => mr } = {}) {
  const root = join(dir, "gitlab"),
    origin = join(root, `${PROJECT}.git`),
    run = (...args) =>
      execFileSync("git", args, { stdio: ["ignore", "pipe", "pipe"] })
        .toString()
        .trim(),
    git = (...args) => run(`--git-dir=${origin}`, ...args),
    head = (branch) => {
      try {
        return git("rev-parse", "--verify", "--quiet", `refs/heads/${branch}`);
      } catch {
        return undefined;
      }
    };
  mkdirSync(dirname(origin), { recursive: true });
  run("clone", "-q", "--bare", repo, origin);
  git("config", "http.receivepack", "true");

  const state = { mrs: [], red: 0, seen: [], asked: [], issues: [] };
  const server = createServer((req, res) => {
    const url = new URL(req.url, "http://localhost"),
      path = url.pathname.replace(/^\/gitlab/, "");
    if (!path.startsWith("/api/v4/")) return pushed(root, path, url, req, res);
    let text = "";
    req.on("data", (d) => (text += d));
    req.on("end", () => {
      const say = (status, body) => {
        res.writeHead(status, { "content-type": "application/json" });
        res.end(typeof body === "string" ? body : JSON.stringify(body));
      };
      if (req.headers["private-token"] !== TOKEN) return say(401, { message: "401 Unauthorized" });
      state.asked.push(`${req.method} ${path.slice("/api/v4".length)}${url.search}`);
      try {
        const [status, body] = answer(req.method, path.slice("/api/v4".length), url.searchParams, text);
        say(status, body);
      } catch (error) {
        say(500, { message: String(error) });
      }
    });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const address = `http://127.0.0.1:${server.address().port}/gitlab`;
  run("-C", repo, "remote", "add", "origin", `${address}/${PROJECT}.git`);
  // Waiting for it would keep this very process from answering.
  await promisify(execFile)("git", ["-C", repo, "fetch", "-q", "origin"]);

  const conflicts = (mr) => {
    try {
      if (mr.state === "opened") git("merge-tree", "--write-tree", "main", head(mr.source_branch));
      return false;
    } catch {
      return true;
    }
  };
  const shown = (mr) => {
    const sha = mr.merged ?? head(mr.source_branch),
      stuck = conflicts(mr);
    if (!stuck && !state.seen.includes(sha)) state.seen.push(sha);
    const n = state.seen.indexOf(sha),
      status = n < state.red ? "failed" : "success";
    const pipeline = { id: n + 1, sha, ref: mr.source_branch, status, web_url: `${address}/pipelines/${n + 1}` };
    const about = { sha, has_conflicts: stuck, draft: /^draft:/i.test(mr.title) };
    const held = stuck ? "conflict" : about.draft ? "draft_status" : "mergeable";
    // GitLab runs nothing for one that conflicts.
    return change({ ...mr, ...about, detailed_merge_status: held, head_pipeline: stuck ? null : pipeline });
  };
  const project = {
    id: ID,
    http_url_to_repo: `${address}/${PROJECT}.git`,
    ssh_url_to_repo: `git@127.0.0.1:${PROJECT}`,
  };

  function answer(method, path, query, text) {
    const said = text ? JSON.parse(text) : {};
    if (path === `/projects/${encodeURIComponent(PROJECT)}`) return [200, project];
    if (path === `/projects/${encodeURIComponent(PROJECT)}/issues`)
      return [200, state.issues.filter((i) => i.labels.includes(query.get("labels"))).slice(...page(query))];
    if (!path.startsWith(`/projects/${ID}/`)) return [404, { message: "404 Project Not Found" }];
    const [what, which, more] = path.split("/").slice(3),
      mr = state.mrs.find((m) => String(m.iid) === which);
    if (what === "repository")
      return which === "branches"
        ? [200, { commit: { id: head(decodeURIComponent(more)) } }]
        : [200, { parent_ids: git("rev-list", "--parents", "-1", more).split(" ").slice(1) }];
    if (what === "pipelines") {
      const status = Number(which) <= state.red ? "failed" : "success";
      return [200, [{ id: 1, name: "build", status, failure_reason: state.reason, web_url: `${address}/jobs/1` }]];
    }
    if (what === "jobs") return [200, state.log ?? "\x1b[31mexpected 3, got 4\x1b[0m"];
    if (what !== "merge_requests") return [404, { message: "404 Not Found" }];
    if (method === "GET" && !which)
      return [200, state.mrs.filter((m) => m.source_branch === query.get("source_branch")).toReversed()];
    if (method === "POST") {
      if (state.mrs.some((m) => m.source_branch === said.source_branch && m.state === "opened"))
        return [409, { message: "Another open merge request already exists for this source branch" }];
      if (!head(said.source_branch)) return [400, { message: "source branch does not exist" }];
      const iid = state.mrs.length + 1,
        updated_at = "2026-01-01T00:00:00Z";
      const made = { iid, state: "opened", source_project_id: ID, web_url: `${address}/-/merge_requests/${iid}` };
      state.mrs.push({ ...made, ...said, updated_at, edits: 0 });
      return [201, shown(state.mrs.at(-1))];
    }
    if (!mr) return [404, { message: "404 Not found" }];
    if (method === "PUT" && more === "merge") return merge(mr, said);
    if (method === "PUT") Object.assign(mr, said, { edits: mr.edits + ("description" in said ? 1 : 0) });
    return [200, shown(mr)];
  }

  /** As with "Squash commits" and "Delete source branch". */
  function merge(mr, { sha, squash }) {
    const now = shown(mr);
    if (state.refuse) return [state.refuse, { message: "it cannot be merged" }];
    if (sha !== now.sha) return [409, { message: "SHA does not match HEAD of source branch" }];
    if (now.detailed_merge_status !== "mergeable") return [405, { message: "405 Method Not Allowed" }];
    const who = ["-c", "user.name=gitlab", "-c", "user.email=noreply@example.com"],
      parents = ["-p", git("rev-parse", "main"), ...(squash ? [] : ["-p", sha])],
      tree = git("merge-tree", "--write-tree", "main", sha).split("\n")[0];
    git("update-ref", "refs/heads/main", git(...who, "commit-tree", tree, ...parents, "-m", `Merged !${mr.iid}`));
    git("update-ref", "-d", `refs/heads/${mr.source_branch}`);
    Object.assign(mr, { state: "merged", merged: sha });
    return [200, shown(mr)];
  }

  return {
    address,
    state,
    settings: { url: address },
    prs: () => state.mrs.map((m) => ({ ...m, state: m.state === "opened" ? "OPEN" : m.state.toUpperCase() })),
    fail: (red) => (state.red = red),
    show: (what) => git("show", what),
    others: (file, text) => {
      const blob = execFileSync("git", [`--git-dir=${origin}`, "hash-object", "-w", "--stdin"], { input: text });
      const index = { env: { ...process.env, GIT_INDEX_FILE: join(dir, `index-${Date.now()}`) } },
        plumb = (...args) =>
          execFileSync("git", [`--git-dir=${origin}`, ...args], index)
            .toString()
            .trim();
      plumb("read-tree", "main");
      plumb("update-index", "--add", "--cacheinfo", `100644,${blob.toString().trim()},${file}`);
      const who = ["-c", "user.name=o", "-c", "user.email=o@example.com"];
      const made = git(...who, "commit-tree", plumb("write-tree"), "-p", git("rev-parse", "main"), "-m", "Others");
      git("update-ref", "refs/heads/main", made);
    },
    close: () => new Promise((r) => (server.closeAllConnections(), server.close(r))),
  };
}

const page = (query) => {
  const size = Number(query.get("per_page") ?? 20),
    n = Number(query.get("page") ?? 1);
  return [(n - 1) * size, n * size];
};

/** Hands a push or a fetch to the program that comes with Git for this. */
function pushed(root, path, url, req, res) {
  const cgi = spawn("git", ["http-backend"], {
    env: {
      ...process.env,
      GIT_PROJECT_ROOT: root,
      GIT_HTTP_EXPORT_ALL: "1",
      PATH_INFO: path,
      QUERY_STRING: url.search.slice(1),
      REQUEST_METHOD: req.method,
      CONTENT_TYPE: req.headers["content-type"] ?? "",
      HTTP_CONTENT_ENCODING: req.headers["content-encoding"] ?? "",
      GIT_PROTOCOL: req.headers["git-protocol"] ?? "",
    },
  });
  req.pipe(cgi.stdin);
  const parts = [];
  cgi.stdout.on("data", (d) => parts.push(d));
  cgi.on("close", () => {
    const all = Buffer.concat(parts),
      at = all.indexOf("\r\n\r\n");
    const headers = Object.fromEntries(
      all
        .subarray(0, at)
        .toString()
        .split("\r\n")
        .map((l) => l.split(/: (.*)/).slice(0, 2)),
    );
    const { Status: status = "200", ...rest } = headers;
    res.writeHead(parseInt(status), rest);
    res.end(all.subarray(at + 4));
  });
}
