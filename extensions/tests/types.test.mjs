// What an editor shows somebody who writes an extension: the interfaces of the kit, against all the code we give away.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../..", import.meta.url)),
  tsc = join(root, "apps/desktop/node_modules/.bin/tsc");
/** The mistakes that it finds in some files, beside the kit. */
function mistakes(files) {
  const dir = mkdtempSync(join(tmpdir(), "weir-types-"));
  try {
    for (const f of ["weir.mjs", "weir.d.mts"]) copyFileSync(join(root, "templates/scaffold", f), join(dir, f));
    for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, name), text);
    const options = { target: "ES2023", lib: ["ES2023", "DOM", "DOM.Iterable"], module: "ESNext", types: [] };
    const compilerOptions = { ...options, moduleResolution: "bundler", allowJs: true, noEmit: true };
    writeFileSync(join(dir, "tsconfig.json"), JSON.stringify({ compilerOptions, files: Object.keys(files) }));
    return execFileSync(tsc, ["-p", dir], { encoding: "utf8" });
  } catch (error) {
    return String(error.stdout);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
const read = (path) => readFileSync(join(root, path), "utf8");

test("everything that we give away fits the interfaces", () => {
  const kinds = ["trigger", "step", "notifier", "runner", "host"].map((k) => [
    `${k}.mjs`,
    read(`templates/scaffold/${k}/main.mjs`),
  ]);
  const ours = ["github", "http-notify"].map((x) => [`${x}.mjs`, read(`extensions/${x}/main.mjs`)]);
  const lab = [
    ["gitlab.mjs", read("extensions/gitlab/gitlab.mjs")],
    ["lab.mjs", read("extensions/gitlab/main.mjs")],
  ];
  assert.equal(mistakes(Object.fromEntries([...kinds, ...ours, ...lab])), "");
});
test("a mistake is shown where it is made", () => {
  const good = read("templates/scaffold/trigger/main.mjs"),
    host = read("templates/scaffold/host/main.mjs");
  assert.match(
    mistakes({ "a.mjs": good.replace("async poll(", "async pol(") }),
    /'?pol'? does not exist|'poll' is missing/,
  );
  assert.match(mistakes({ "a.mjs": good.replace("cursor, emit", "cursor, emitt") }), /emitt/);
  assert.match(mistakes({ "a.mjs": host.replace("async merge(", "async mergee(") }), /merge/);
  // This one would merge what nobody has approved.
  assert.match(mistakes({ "a.mjs": host.replace("run.approved", "run.aproved") }), /aproved/);
});
