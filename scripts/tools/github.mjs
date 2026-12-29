// A stand-in for GitHub: a bare repository beside the real one, and a `gh` that keeps pull requests in a file.
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const git = (dir, ...args) =>
  execFileSync("git", [`--git-dir=${dir}`, ...args])
    .toString()
    .trim();

/** Puts `gh` into `bin` and gives `repo` an origin. The path looks like an address on GitHub, which is all Weir asks. */
export function github(dir, repo) {
  const origin = join(dir, "github.com/acme/shop.git"),
    state = join(dir, "github.json"),
    bin = join(dir, "bin");
  mkdirSync(dirname(origin), { recursive: true });
  mkdirSync(bin);
  execFileSync("git", ["clone", "-q", "--bare", repo, origin]);
  execFileSync("git", ["-C", repo, "remote", "add", "origin", origin]);
  execFileSync("git", ["-C", repo, "fetch", "-q", "origin"]);
  const save = (v) => writeFileSync(state, JSON.stringify(v));
  save({ origin, prs: [], red: 0, seen: [] });
  writeFileSync(
    join(bin, "gh"),
    `#!${process.execPath}\nimport(${JSON.stringify(import.meta.url)}).then((m) => m.gh(${JSON.stringify(state)}));\n`,
  );
  chmodSync(join(bin, "gh"), 0o755);
  const read = () => JSON.parse(readFileSync(state, "utf8"));
  return {
    bin,
    prs: () => read().prs,
    /** The checks of the next so many commits fail. */
    fail: (red) => save({ ...read(), red }),
    show: (what) => git(origin, "show", what),
    /** Somebody else changes a file on the base branch. */
    others: (file, text) => {
      const clone = join(dir, `others-${Date.now()}`);
      execFileSync("git", ["clone", "-q", origin, clone]);
      writeFileSync(join(clone, file), text);
      const g = (...args) =>
        execFileSync("git", ["-C", clone, "-c", "user.name=o", "-c", "user.email=o@example.com", ...args]);
      g("add", "-A");
      g("commit", "-q", "-m", "Others");
      g("push", "-q", "origin", "HEAD:main");
    },
  };
}

/** What `gh` does when it is called with the arguments of this process. */
export function gh(file) {
  const s = JSON.parse(readFileSync(file, "utf8")),
    [what, how, ...rest] = process.argv.slice(2),
    flag = (name) => rest[rest.indexOf(`--${name}`) + 1],
    head = (branch) => {
      try {
        return git(s.origin, "rev-parse", "--verify", "--quiet", `refs/heads/${branch}`);
      } catch {
        return undefined;
      }
    },
    pr = s.prs.find((p) => String(p.number) === rest[0]),
    say = (v) => console.log(typeof v === "string" ? v : JSON.stringify(v)),
    fail = (m) => {
      console.error(m);
      process.exit(1);
    };
  if (what === "run") return say([{ status: "completed" }]);
  if (what !== "pr") return fail(`unexpected: gh ${what}`);
  if (how === "list") {
    const mine = s.prs.filter((p) => p.branch === flag("head")).at(-1);
    if (!mine) return say([]);
    let mergeStateStatus = "CLEAN";
    try {
      if (mine.state === "OPEN") git(s.origin, "merge-tree", "--write-tree", "main", head(mine.branch));
    } catch {
      mergeStateStatus = "DIRTY";
    }
    return say([{ ...mine, mergeStateStatus, headRefOid: mine.merged ?? head(mine.branch) }]);
  }
  if (how === "create") {
    if (s.prs.some((p) => p.branch === flag("head") && p.state === "OPEN")) fail("a pull request already exists");
    if (!head(flag("head"))) fail("there is no such branch");
    const number = s.prs.length + 1;
    s.prs.push({
      number,
      url: `https://github.com/acme/shop/pull/${number}`,
      state: "OPEN",
      isDraft: false,
      branch: flag("head"),
      edits: 0,
    });
  } else if (how === "edit") pr.edits++;
  else if (how === "view") {
    const sha = head(pr.branch);
    if (!s.seen.includes(sha)) s.seen.push(sha);
    const red = s.seen.indexOf(sha) < s.red;
    say({
      updatedAt: "2026-01-01T00:00:00Z",
      statusCheckRollup: [{ name: "build", conclusion: red ? "FAILURE" : "SUCCESS" }],
    });
  } else if (how === "merge") {
    const sha = head(pr.branch);
    if (flag("match-head-commit") !== sha) fail("the head of the pull request has moved");
    // As with "Squash and merge", and with a branch that is deleted afterwards.
    const who = ["-c", "user.name=github", "-c", "user.email=noreply@example.com"],
      base = git(s.origin, "rev-parse", "main"),
      tree = git(s.origin, "merge-tree", "--write-tree", "main", sha).split("\n")[0];
    git(
      s.origin,
      "update-ref",
      "refs/heads/main",
      git(s.origin, ...who, "commit-tree", tree, "-p", base, "-m", `Squashed ${pr.number}`),
    );
    git(s.origin, "update-ref", "-d", `refs/heads/${pr.branch}`);
    Object.assign(pr, { state: "MERGED", merged: sha });
  } else fail(`unexpected: gh pr ${how}`);
  if (existsSync(file)) writeFileSync(file, JSON.stringify(s));
}
