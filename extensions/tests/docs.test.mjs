// The example in the documentation is a whole extension. Here it is taken out of the page and checked.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../..", import.meta.url)),
  weir = process.env.WEIR_BIN ?? join(root, "target/debug/weir");

for (const page of ["extensions.md", "extensions.ko.md"])
  test(`the example in ${page} works as it is written`, () => {
    const text = readFileSync(join(root, "docs", page), "utf8"),
      dir = mkdtempSync(join(tmpdir(), "weir-docs-"));
    try {
      const files = [...text.matchAll(/^```\w+ (\S+)\n([^]*?)^```$/gm)];
      assert.equal(files.length, 5, "a file is missing from the page");
      for (const [, name, body] of files) {
        mkdirSync(dirname(join(dir, name)), { recursive: true });
        writeFileSync(join(dir, name), body);
      }
      copyFileSync(join(root, "templates/scaffold/weir.mjs"), join(dir, "weir.mjs"));
      const said = execFileSync(weir, ["ext", "check", dir], { encoding: "utf8" });
      assert.equal(said.trim().split("\n").length, 5, said);
    } catch (error) {
      assert.fail(`${error.message}\n${error.stdout ?? ""}`);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
