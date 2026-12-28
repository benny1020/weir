// Every page, in both languages, both themes and three widths.
import assert from "node:assert/strict";
import test from "node:test";
import { open, until } from "./lib.mjs";

const PAGES = [
  "inbox",
  "start",
  "runs",
  "runs/1",
  "runs/1/build",
  "pipelines",
  "pipelines/demo",
  "agents",
  "extensions",
];
const MORE = [
  "history/demo",
  "runs/1/build/demo-developer@1",
  "repositories",
  "repositories/demo-shop",
  "settings/models",
  "settings/rules",
  "settings/secrets",
];
const LAST = ["settings/general", "settings/record", "setup"];

for (const [language, theme] of [
  ["ko", "dark"],
  ["en", "light"],
])
  test(`pages in ${language}, ${theme}`, async () => {
    const w = await open({ language });
    const { page: p, call } = w;
    try {
      const { run } = await call("demo");
      const v = await until("it waits", async () => (await call("runs.get", { id: run })).wait);
      const choices = Object.fromEntries(v.payload.decisions.map((d) => [d.key, d.options[0].id]));
      await call("waits.decide", { id: v.id, decision: { action: "approve", choices, viewed: [] } });
      const final = await until("the code is ready", async () => {
        const { wait } = await call("runs.get", { id: run });
        return wait && wait.id !== v.id && wait;
      });
      await p.evaluate((t) => localStorage.setItem("weir-theme", t), theme);
      await p.reload();
      for (const width of [1440, 1100, 880]) {
        await p.setViewportSize({ width, height: 800 });
        for (const path of [...PAGES, `inbox/${final.id}`, ...MORE, ...LAST]) {
          await w.go(`/${path}`);
          const seen = await p.evaluate(() => ({
            words: document.body.innerText.trim().length,
            wide: document.documentElement.scrollWidth - innerWidth,
            // Everything that can be pressed or filled in has a name for a screen reader.
            nameless: [...document.querySelectorAll("button, a, input, select, textarea")]
              .filter((e) => {
                const label = e.closest("label") ?? (e.id && document.querySelector(`label[for="${e.id}"]`));
                const own = e.getAttribute("aria-label") || (/^(BUTTON|A)$/.test(e.tagName) && e.textContent?.trim());
                return !own && !label?.textContent?.trim();
              })
              .map((e) => e.outerHTML.slice(0, 120)),
            // Text that runs out of its button.
            cut: [...document.querySelectorAll(".btn")]
              .filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 2)
              .map((e) => e.textContent),
            hangul: document.documentElement.innerText.match(/[가-힣]+/g)?.length ?? 0,
          }));
          const at = `${path} at ${width}`;
          assert.ok(seen.words > 20, `${at} is empty`);
          assert.ok(seen.wide <= 0, `${at} is ${seen.wide}px too wide`);
          assert.deepEqual(seen.nameless, [], at);
          assert.deepEqual(seen.cut, [], at);
        }
      }
      assert.deepEqual(w.problems, []);
    } finally {
      await w.close();
    }
  });
