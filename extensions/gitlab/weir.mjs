// The whole Weir extension kit for Node: one file, no packages to install.
//
//   import { start } from "./weir.mjs";
//   start({ triggers: { ticket: { async poll({ config, emit }) { … } } } });
//
// Each part is an object with one method. What it gets and gives back is written in weir.d.mts, which an editor shows
// while you type. Throw an Error to fail, or `retry("…")` when trying again may help.
import { execFile } from "node:child_process";
import { createInterface } from "node:readline";

const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");

/**
 * The outside is not ready yet. Weir calls again after this many seconds. With `person` it goes on only when somebody
 * does something elsewhere, so people are told.
 */
export class Wait {
  constructor(seconds, reason = "", { person = false } = {}) {
    Object.assign(this, { seconds, reason, person });
  }
}
/** An error that is worth another try, such as a dropped connection. */
export const retry = (message) => Object.assign(new Error(message), { retry: true });

/** What Weir calls, and the method of the part that answers. */
const PARTS = {
  triggers: ["poll", "poll"],
  steps: ["run", "run"],
  notifiers: ["notify", "notify"],
  runners: ["agent", "run"],
};
/** The steps of a code host, which are the methods of one part. */
const HOST = ["pr", "checks", "merge"];

/** Hands each call of Weir to its part. */
export function start(parts) {
  const answers = new Map();
  for (const id of parts.host ? HOST : []) {
    if (typeof parts.host[id] !== "function") throw new Error(`a host needs a method called ${id}`);
    answers.set(`run:${id}`, (params) => parts.host[id](params));
  }
  for (const [kind, [call, method]] of Object.entries(PARTS))
    for (const [id, part] of Object.entries(parts[kind] ?? {})) {
      if (typeof part?.[method] !== "function") throw new Error(`${kind}.${id} needs a method called ${method}`);
      answers.set(`${call}:${id}`, (params) => part[method](params));
    }
  // Anything printed by accident must not look like an answer.
  console.log = (...said) => send({ log: said.map((s) => (typeof s === "string" ? s : JSON.stringify(s))).join(" ") });
  const stop = new AbortController();
  createInterface({ input: process.stdin }).on("line", async (line) => {
    const { id, method, params, cancel } = JSON.parse(line);
    if (cancel) {
      stop.abort();
      process.exit(1);
    }
    trusted = params.settings?.url;
    example = params.example;
    try {
      const answer = answers.get(method);
      if (!answer) throw new Error(`this extension has no "${method}"`);
      const result = await answer({
        settings: {},
        ...params,
        signal: stop.signal,
        emit: (event) => {
          if (!event?.id) throw new Error("an event needs an id that is the same every time");
          send({ emit: { id: String(event.id), data: event.data ?? {} } });
        },
        log: (text) => send({ log: String(text) }),
      });
      if (result instanceof Wait) send({ id, wait: { ...result } });
      else send({ id, result: result ?? {} });
    } catch (error) {
      send({ id, error: { message: error?.message ?? String(error), retry: error?.retry === true } });
    }
    process.stdout.write("", () => process.exit(0));
  });
}

/** The address in the settings of the extension. The person who filled it in may have chosen one without https. */
let trusted;
/** While `weir ext check` looks at an example input, the answers of services and programs come from there. */
let example;

/**
 * fetch() for services that answer in JSON: gives back what is in the answer and turns bad ones into readable errors.
 * What it sends can hold a token, so it goes only where nobody can read along, and never on to another server.
 */
export async function http(url, { json, headers, ...options } = {}) {
  let to = new URL(url);
  const method = options.method ?? (json === undefined ? "GET" : "POST");
  const here = ["localhost", "127.0.0.1", "[::1]"].includes(to.hostname);
  if (to.username || to.password) throw new Error("an address has no name and no password in it");
  const chosen = trusted && to.origin === new URL(trusted).origin;
  if (to.protocol !== "https:" && !(to.protocol === "http:" && (here || chosen)))
    throw new Error(`the address of ${to.host} has to start with https://`);
  if (example) return answered(example.http ?? {}, method, to);
  const body = json === undefined ? {} : { body: JSON.stringify(json) };
  const about = { accept: "application/json", ...(json === undefined ? {} : { "content-type": "application/json" }) };
  const ask = { signal: AbortSignal.timeout(30_000), ...options, ...body, method, redirect: "manual" };
  let response;
  for (let turns = 0; ; turns++) {
    try {
      response = await fetch(to, { ...ask, headers: { ...about, ...headers } });
    } catch (error) {
      throw retry(`${to.host} did not answer: ${error.cause?.code ?? error.message}`);
    }
    const next = response.status >= 300 && response.status < 400 && response.headers.get("location");
    if (!next) break;
    const there = new URL(next, to);
    if (there.origin !== to.origin || method !== "GET" || turns === 5)
      throw new Error(`${to.host} sent the question on to ${there.host}. Is the address right, and the token valid?`);
    to = there;
  }
  return read(to, response.status, await response.text());
}

function read(to, status, text) {
  let body = text;
  try {
    body = JSON.parse(text);
  } catch {
    /* not JSON */
  }
  if (status >= 200 && status < 300) return body;
  const again = status === 429 || status >= 500;
  throw Object.assign(new Error(`${to.host} answered ${status}: ${text.slice(0, 300)}`), { status, retry: again });
}

/** `"GET /issues?state=open": […]` answers every question with that path and at least these values. */
function answered(all, method, to) {
  const fits = (key) => {
    const [how, where] = key.split(" "),
      want = new URL(where, to);
    const asked = [...want.searchParams].every(([k, v]) => to.searchParams.getAll(k).includes(v));
    return how === method && want.pathname === to.pathname && asked;
  };
  const key = Object.keys(all)
    .filter(fits)
    .sort((a, b) => b.length - a.length)[0];
  if (!key) throw new Error(`the example has no answer for "${method} ${to.pathname}${to.search}"`);
  const { status, body } = all[key] ?? {};
  return Number.isInteger(status) && body !== undefined ? read(to, status, JSON.stringify(body)) : all[key];
}

/**
 * Runs a program and gives back what it printed. Always with a list of arguments and never through a shell, so that a
 * title cannot become a command.
 */
export const command = (name, args, { cwd, input = "", env = {} } = {}) =>
  new Promise((resolve, reject) => {
    if (example) {
      const line = [name, ...args].join(" "),
        known = Object.keys(example.commands ?? {}).filter((c) => line.startsWith(c));
      const said = known.sort((a, b) => b.length - a.length)[0];
      if (said === undefined) return reject(new Error(`the example has no answer for "${line}"`));
      return resolve(example.commands[said]);
    }
    const surroundings = { ...process.env, GIT_TERMINAL_PROMPT: "0", ...env };
    const child = execFile(name, args, { cwd, maxBuffer: 20e6, env: surroundings }, (error, out, said) => {
      if (!error) return resolve(out.trim());
      if (error.code === "ENOENT") return reject(new Error(`${name} is not installed`));
      const text = (said || error.message).trim();
      const passing = /timeout|timed out|connection|could not resolve|502|503/i.test(text);
      reject(passing ? retry(text) : new Error(text));
    });
    // It may be done before it has read all of it.
    child.stdin.on("error", () => {});
    child.stdin.end(input);
  });

/**
 * Pushes what a run has made to its branch. The branch belongs to this run alone: a rerun may replace what an earlier
 * attempt pushed, and nothing else. After a merge the server may have deleted it, and then it has to be still gone.
 */
export async function push({ dir, branch }) {
  const ref = `refs/heads/${branch}`,
    git = (...args) => command("git", args, { cwd: dir });
  try {
    const there = await git("ls-remote", "--heads", "--", "origin", ref);
    const lease = there ? "--force-with-lease" : `--force-with-lease=${ref}:`;
    await git("-c", "core.hooksPath=/dev/null", "push", lease, "--quiet", "--", "origin", `HEAD:${ref}`);
  } catch (error) {
    if (/could not read (Username|Password)|Authentication failed|Permission denied \(/i.test(error.message))
      throw new Error("git cannot sign in to the server of this repository. Try `git push` in it from a terminal once");
    throw error;
  }
}

/**
 * The end of a log, for a person and for the agent that has to put it right: the last lines, none of them endless, and
 * without the signs that move the cursor of a terminal, colour it or hide something.
 */
export function ending(log, lines = 40) {
  const shown = log
    .slice(-65_536)
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, "")
    .replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, "")
    .split("\n")
    // What was written over again in one line, such as the bar of a download.
    .map((l) => l.replace(/\r+$/, "").split("\r").at(-1))
    .map((l) => l.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]/g, ""))
    .map((l) => (l.length > 400 ? `${l.slice(0, 400)}…` : l));
  return shown.join("\n").trim().split("\n").slice(-lines).join("\n").slice(-8_000);
}
