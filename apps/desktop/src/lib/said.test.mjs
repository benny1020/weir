// Reads the core for every sentence that people can get to see.
import { readdirSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { explain, said } from "./said";
import { KO } from "./said.ko";
import { setLanguage } from "./words";

const CORE = new URL("../../../../crates/weir-core/src/", import.meta.url);
const TEXT = String.raw`"((?:[^"\\]|\\[^])*)"`;
const MADE = String.raw`(?:format!\(\s*)?${TEXT}`;
const SAYS = [
  String.raw`(?:bail!|anyhow!)\(\s*${TEXT}`,
  String.raw`\.(?:with_)?context\(\s*(?:\|\|\s*)?${MADE}\s*\)`,
  String.raw`Issue::(?:plain|at)\([^"]*?${TEXT}`,
  String.raw`\b(?:bad|out\.push|fail|other|Trouble::Other)\(\s*${MADE}`,
  String.raw`(?:Err|Some)\(\s*${MADE}\s*[,)]`,
  String.raw`Outcome::(?:Failed|Limit)\(\s*${MADE}`,
  String.raw`then(?:_some)?\(\s*(?:\|\|\s*)?\{?\s*${MADE}`,
  String.raw`const CUT_OFF: &str = ${TEXT}`,
  String.raw`let (?:m|why) = ${MADE}`,
  String.raw`(?:write!\(f, |f\.write_str\()${TEXT}`,
];
/** What a value has to look like, as the YAML reader puts it into its own sentence, and an example of a file. */
const INSIDE = [/^0, 1 or `risk`$/, / or `\{\}`$/, /^text or a list/, /^name: /];

/** The extensions that come with the app, and the kit that is in each of them. */
const EXTENSIONS = new URL("../../../../extensions/", import.meta.url);
const SPOKEN = [
  String.raw`(?:new Error|retry|conflict)\(\s*(["\x60])((?:[^\\]|\\[^])*?)\1`,
  String.raw`new Wait\([^,]+,\s*(["\x60])((?:[^\\]|\\[^])*?)\1`,
  String.raw`error\.message =\s*(["\x60])((?:[^\\]|\\[^])*?)\1`,
  String.raw`^  [a-z_]+: (")(.*)",$`,
  String.raw`\?\? (\x60)(.*?)\x60\)`,
];
function spoken() {
  const out = new Set();
  for (const file of ["github/main.mjs", "github/weir.mjs", "gitlab/main.mjs", "gitlab/gitlab.mjs"]) {
    const code = readFileSync(new URL(file, EXTENSIONS), "utf8");
    for (const says of SPOKEN)
      for (const [, , raw] of code.matchAll(new RegExp(says, "gm"))) {
        const text = raw
          .replace(/\$\{(?:[^{}]|\{[^{}]*\})*\}/g, "{}")
          .replace(/\\n/g, "\n")
          .replace(/\\(.)/g, "$1");
        if (/[a-z]{2,} [a-z`{$]/i.test(text)) out.add(text);
      }
  }
  return [...out];
}

function sentences() {
  const out = new Set();
  for (const file of readdirSync(CORE, { recursive: true }).filter((f) => f.endsWith(".rs"))) {
    const code = readFileSync(new URL(file, CORE), "utf8").split("\n#[cfg(test)]")[0];
    for (const says of SAYS)
      for (const [, raw] of code.matchAll(new RegExp(says, "g"))) {
        const text = raw
          .replace(/\\\n\s*/g, "")
          .replace(/\\n/g, "\n")
          .replace(/\\(.)/g, "$1")
          .replace(/\{\{|\}\}|\{[^{}]*\}/g, (x) => (x === "{{" ? "{" : x === "}}" ? "}" : "{}"));
        if (/[a-z]{2,}[:,.]? [a-z`{$]/i.test(text) && !INSIDE.some((x) => x.test(text))) out.add(text);
      }
  }
  return [...out];
}

it("has a Korean sentence for everything that the core says", () => {
  const all = sentences();
  expect(all.length).toBeGreaterThan(180);
  expect(all.filter((s) => !(s in KO))).toEqual([]);
});
it("has one for everything that the extensions for GitHub and GitLab say", () => {
  const all = spoken();
  expect(all.length).toBeGreaterThan(40);
  expect(all.filter((s) => !(s in KO))).toEqual([]);
});
it("keeps the values", () => {
  const holes = (s) => s.split("{}").length;
  expect(Object.entries(KO).filter(([en, ko]) => holes(en) !== holes(ko))).toEqual([]);
});
it("says it in the language of the person", () => {
  globalThis.document ??= { documentElement: {} };
  setLanguage("ko");
  expect(said("run 7 does not exist")).toBe("실행 7번이 없습니다");
  expect(said("Reviewer: the time limit was reached")).toBe("Reviewer: 시간 한도에 닿았습니다");
  expect(
    said("did not get through its harness in 3 tries:\n- tests\nExisting tests may not be deleted. Bring back: a.js"),
  ).toBe("3번 고쳤지만 하네스를 통과하지 못했습니다:\n- tests\n있던 테스트는 지울 수 없습니다. 되살려야 할 것: a.js");
  // The words of an agent stay as they are.
  expect(said("The list is empty")).toBe("The list is empty");
  expect(explain("this folder is not a Git repository: git rev-parse: fatal: no")).toEqual({
    text: "Git 레포지토리가 아닌 폴더입니다",
    more: "git rev-parse: fatal: no",
  });
  expect(explain("something new: 7")).toEqual({ text: "문제가 생겨 하지 못했습니다", more: "something new: 7" });
  setLanguage("en");
  expect(explain("say why")).toEqual({ text: "Say why", more: undefined });
  expect(explain("git is not installed: no such file")).toEqual({ text: "Git is not installed", more: "no such file" });
  setLanguage("ko");
});
