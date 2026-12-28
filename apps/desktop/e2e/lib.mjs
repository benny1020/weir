// Starts Weir on a throwaway folder and opens it in a headless browser.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

const root = new URL("../../..", import.meta.url).pathname;
function browserPath() {
  if (process.env.CHROME) return process.env.CHROME;
  const cache = join(homedir(), "Library/Caches/ms-playwright");
  const dir =
    existsSync(cache) &&
    readdirSync(cache)
      .filter((d) => d.startsWith("chromium_headless_shell-"))
      .sort()
      .pop();
  return dir
    ? join(cache, dir, "chrome-headless-shell-mac-arm64/chrome-headless-shell")
    : "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
}
export async function open({ width = 1440, height = 900, scale = 1, fast = false, video } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "weir-e2e-"));
  const bin = process.env.WEIR_BIN ?? join(root, "target/debug/weir");
  const core = spawn(
    bin,
    [
      "serve",
      "--port",
      "0",
      "--home",
      join(dir, "home"),
      "--data",
      join(dir, "data"),
      "--ui",
      join(root, "apps/desktop/dist"),
    ],
    { env: { ...process.env, ...(fast ? { WEIR_DEMO_FAST: "1" } : {}) } },
  );
  const url = await new Promise((resolve, reject) => {
    let out = "";
    core.stdout.on("data", (d) => {
      out += d;
      const m = /http:\S+/.exec(out);
      if (m) resolve(m[0]);
    });
    core.stderr.on("data", (d) => process.stderr.write(d));
    core.on("exit", () => reject(new Error("weir stopped")));
  });
  const browser = await chromium.launch({ executablePath: browserPath() });
  const context = await browser.newContext({
    viewport: { width, height },
    deviceScaleFactor: scale,
    ...(video ? { recordVideo: { dir: video, size: { width, height } } } : {}),
  });
  const page = await context.newPage(),
    problems = [];
  page.on("pageerror", (e) => problems.push(`page: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error") problems.push(`console: ${m.text()}`);
  });
  await page.goto(url);
  const call = (method, params = {}) =>
    page.evaluate(
      async ([m, p]) => {
        const r = await fetch("/api/call", {
          method: "POST",
          headers: { "x-weir-token": sessionStorage.getItem("weir-token") },
          body: JSON.stringify({ method: m, params: p }),
        });
        const b = await r.json();
        if (b.error) throw new Error(b.error);
        return b.ok;
      },
      [method, params],
    );
  return {
    page,
    call,
    problems,
    dir,
    close: async () => {
      await context.close();
      await browser.close();
      core.kill();
      rmSync(dir, { recursive: true, force: true });
    },
  };
}
