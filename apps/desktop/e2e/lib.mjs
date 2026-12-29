// Starts Weir on a throwaway folder and opens it in a headless browser.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, realpathSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../..", import.meta.url));

function browserPath() {
  if (process.env.CHROME) return process.env.CHROME;
  const cache = join(homedir(), "Library/Caches/ms-playwright");
  const shells = existsSync(cache) ? readdirSync(cache).filter((d) => d.startsWith("chromium_headless_shell-")) : [];
  const newest = shells.sort().pop();
  return newest
    ? join(cache, newest, "chrome-headless-shell-mac-arm64/chrome-headless-shell")
    : "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
}

/** `fast` plays the demo's answers without the pauses that make it look alive. */
export async function open({
  width = 1440,
  height = 900,
  fast = true,
  setup = true,
  language = "ko",
  env = () => ({}),
} = {}) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "weir-e2e-")));
  const args = ["serve", "--port", "0", "--home", join(dir, "home"), "--data", join(dir, "data")];
  const core = spawn(
    process.env.WEIR_BIN ?? join(root, "target/debug/weir"),
    [...args, "--ui", join(root, "apps/desktop/dist")],
    // Keys saved in a test stay out of the person's keychain.
    {
      env: {
        ...process.env,
        WEIR_NO_LOGIN_PATH: "1",
        WEIR_SECRETS: "memory",
        ...(fast ? { WEIR_DEMO_FAST: "1" } : {}),
        ...env(dir),
      },
    },
  );
  // Also when a test fails halfway, or the whole run is stopped.
  const end = () => core.kill("SIGKILL");
  process.on("exit", end);
  for (const s of ["SIGINT", "SIGTERM"]) process.once(s, () => process.exit(1));
  const url = await new Promise((resolve, reject) => {
    let out = "";
    core.stdout.on("data", (d) => {
      const found = /http:\S+/.exec((out += d));
      if (found) resolve(found[0]);
    });
    core.stderr.on("data", (d) => process.stderr.write(d));
    core.on("exit", () => reject(new Error("weir stopped")));
  });
  const [address, token] = url.split("/#");
  const call = async (method, params = {}) => {
    const answer = await fetch(`${address}/api/call`, {
      method: "POST",
      headers: { "x-weir-token": token },
      body: JSON.stringify({ method, params }),
    });
    const body = await answer.json();
    if (body.error) throw new Error(`${method}: ${body.error}`);
    return body.ok;
  };
  if (setup) await call("setup", { name: "Weir", language, provider: "both" });

  const browser = await chromium.launch({ executablePath: browserPath() });
  const context = await browser.newContext({ viewport: { width, height } });
  const page = await context.newPage();
  page.setDefaultTimeout(40_000);
  const problems = [];
  page.on("pageerror", (e) => problems.push(`page: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && problems.push(`console: ${m.text()}`));
  await page.goto(url);
  return {
    page,
    call,
    problems,
    dir,
    button: (name, more = {}) => page.getByRole("button", { name, ...more }).first(),
    go: async (hash) => {
      await page.evaluate((h) => (location.hash = h), hash);
      await page.waitForTimeout(150);
    },
    close: async () => {
      await browser.close();
      const gone = new Promise((r) => core.on("exit", r));
      core.kill();
      await gone;
      process.off("exit", end);
      rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    },
  };
}

/** Asks until the answer is good, or fails with what it last saw. */
export async function until(what, look, seconds = 40) {
  let last;
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await new Promise((r) => setTimeout(r, 100))) {
    try {
      if ((last = await look())) return last;
    } catch (e) {
      last = e.message;
    }
  }
  throw new Error(`${what}: still ${JSON.stringify(last)}`);
}
