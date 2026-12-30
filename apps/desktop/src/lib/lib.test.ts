import { describe, expect, it } from "vitest";
import { hear } from "./agui";
import { addStep, clean, hasRule, removeStep, setPath, setStep, slug, withRule } from "./edit";
import { layout, lines } from "./map";
import { partsOf, placeOf, repositoryAt, together } from "./places";
import type { RunView, Step } from "./types";

const TEXT = `# our team's way
version: 1
name: Dev
steps:
  - id: design   # keep me
    use: core/agent
    agents: [ architect@1 ]
  - id: dev
    use: core/agent
    agents: [ developer@1 ]
`;
describe("editing a file", () => {
  it("changes only the line it has to", () => {
    const out = setStep(TEXT, "dev", "writes", "code");
    expect(out).toBe(TEXT + "    writes: code\n");
    expect(setStep(out, "dev", "writes", "")).toBe(TEXT);
  });
  it("puts a step where it belongs", () => {
    const out = addStep(TEXT, "design", { id: "plan", use: "core/approval", show: ["design"] }, false);
    expect(out.indexOf("id: plan")).toBeGreaterThan(out.indexOf("id: design"));
    expect(out.indexOf("id: plan")).toBeLessThan(out.indexOf("id: dev"));
    expect(out).toContain("# keep me");
    expect(removeStep(out, "plan")).toBe(TEXT);
  });
  it("writes over a standard instead of copying it", () => {
    const child = "version: 1\nname: Mine\nextends: development@1\n";
    const out = addStep(
      setStep(child, "build", "limits", { minutes: 90 }),
      "build",
      { id: "lint", use: "core/command", with: { run: "make lint" } },
      true,
    );
    expect(out).toContain("- id: build\n    limits: { minutes: 90 }");
    expect(out).toContain("- id: lint\n    after: build");
  });
  it("keeps the order when the step in front is removed", () => {
    const child =
      "version: 1\nname: M\nextends: d@1\nsteps:\n  - id: a\n    after: build\n    use: core/wait\n  - id: b\n    after: a\n    use: core/wait\n";
    expect(removeStep(child, "a")).toContain("- id: b\n    after: build");
  });
  it("leaves nothing empty behind", () => {
    expect(
      clean([
        { use: "a@1", add: { instructions: "", context: [] } },
        { use: "b@1", add: { effort: "high" } },
      ]),
    ).toEqual(["a@1", { use: "b@1", add: { effort: "high" } }]);
    const a = setPath("name: A\nrunner: demo\n", ["harness", "max_rounds"], 3);
    expect(a).toContain("harness:\n  max_rounds: 3");
    expect(setPath(a, ["harness", "max_rounds"], null)).toBe("name: A\nrunner: demo\n");
  });
});

const words = {
  note: () => "",
  start: () => "",
  back: () => "back",
  review: () => "review",
  away: (to: Step) => `to ${to.id}`,
};
const crew = () => ({ name: "A", model: "", provider: "claude" as const });
const step = (id: string, use: string, more: Partial<Step> = {}): Step => ({
  id,
  use,
  ...(use === "core/agent" ? { agents: [{ use: "a@1" }] } : {}),
  ...more,
});
describe("the map", () => {
  const all = [
    step("a", "core/agent", { group: "P" }),
    step("b", "core/agent", { group: "P", agents: [{ use: "a@1" }, { use: "b@1" }], on_fail: { back_to: "a" } }),
    step("c", "core/approval", { group: "P", chat_with: "a" }),
    step("d", "core/agent", { group: "Q" }),
    step("e", "core/command", { group: "Q", on_fail: { back_to: "d" } }),
    step("f", "core/agent", { group: "Q" }),
    step("g", "core/approval", { group: "Q" }),
  ];
  const apart = (m: ReturnType<typeof layout>) => {
    for (const p of m.nodes)
      for (const q of m.nodes)
        if (p.id < q.id)
          expect(
            p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y,
            `${p.id} covers ${q.id}`,
          ).toBe(true);
  };
  it("never puts one step on another", () => {
    apart(layout(all, [], crew, words));
    const kinds = ["core/agent", "core/approval", "core/command", "core/ask"];
    for (let seed = 1; seed < 200; seed++) {
      let r = seed;
      const next = (n: number) => (r = (r * 1103515245 + 12345) & 0x7fffffff) % n;
      apart(
        layout(
          Array.from({ length: 1 + next(25) }, (_, i) =>
            step(`s${i}`, kinds[next(4)], { group: ["", "A", "B"][next(3)] }),
          ),
          [],
          crew,
          words,
        ),
      );
    }
  });
  it("reads from left to right and shows who does what", () => {
    const m = layout(all, [{ use: "core/manual" }], crew, words);
    expect(m.starts[0].x + m.starts[0].w).toBeLessThan(m.nodes[0].x);
    expect(m.nodes.map((n) => n.lane)).toEqual(["agent", "agent", "human", "agent", "auto", "agent", "human"]);
    expect(m.edges.filter((e) => e.back).map((e) => e.label)).toEqual(["back", "review", "back"]);
    expect(m.bands.map((b) => b.name)).toEqual(["P", "Q"]);
  });
  it("keeps a step in one line with the one it goes back to, and says so where it cannot", () => {
    const row = [
      step("a", "core/agent"),
      step("b", "core/agent"),
      step("c", "core/agent"),
      step("d", "core/agent", { on_fail: { back_to: "c" } }),
      step("e", "core/command"),
      step("f", "core/approval", { chat_with: "a" }),
    ];
    const cut = lines(row, 4).map((l) => l.map((s) => s.id));
    expect(cut.flat()).toEqual(["a", "b", "c", "d", "e", "f"]);
    expect(cut.some((l) => l.includes("c") && l.includes("d"))).toBe(true);
    const m = layout(row, [], crew, words, 4);
    expect(m.nodes.find((n) => n.id === "f")!.away).toBe("to a");
    for (const fold of [2, 3, 5]) apart(layout(row, [], crew, words, fold));
  });
  it("is quick enough to draw while typing", () => {
    const many = Array.from({ length: 100 }, (_, i) =>
      step(`s${i}`, ["core/agent", "core/command", "core/approval"][i % 3], { group: `g${Math.floor(i / 8)}` }),
    );
    // The quickest of many: whatever else the computer does at the moment only ever adds to it.
    const times = Array.from({ length: 50 }, () => {
      const t = performance.now();
      layout(many, [], crew, words);
      return performance.now() - t;
    });
    expect(Math.min(...times)).toBeLessThan(4);
  });
});

describe("an answer that arrives piece by piece", () => {
  const word = (at: number, delta: string) => ({ type: "TEXT_MESSAGE_CONTENT", delta, metadata: { at } });
  it("puts the pieces together, also when one is heard twice", () => {
    let w = { text: "", parts: [] };
    for (const e of [word(0, "One "), word(4, "two"), word(4, "two"), word(7, " 😀"), word(10, "!")])
      w = hear(w, e)! as typeof w;
    expect(w.text).toBe("One two 😀!");
    expect(hear(w, word(40, "late"))).toBeNull();
    expect(hear(w, word(0, "Again"))!.text).toBe("Again");
  });
  it("keeps what the agent looked up beside how that went", () => {
    const start = { type: "TOOL_CALL_START", toolCallId: "t", toolCallName: "Read", metadata: { at: 1 } };
    let w = hear({ text: "", parts: [] }, { type: "REASONING_MESSAGE_CHUNK", delta: "Hm", metadata: { at: 0 } })!;
    w = hear(w, start)!;
    w = hear(w, { type: "TOOL_CALL_ARGS", toolCallId: "t", delta: '{"text":"Read a.txt"}' })!;
    w = hear(w, { type: "TOOL_CALL_RESULT", toolCallId: "t", content: "no such file", metadata: { ok: false } })!;
    expect(w.parts).toEqual([
      { kind: "think", text: "Hm" },
      { kind: "tool", id: "t", text: "Read a.txt", ok: false, result: "no such file" },
    ]);
    expect(hear({ text: "", parts: [] }, start)).toBeNull();
  });
});

it("makes a name for files that people recognise", () => {
  expect(slug("Security reviewer")).toBe("security-reviewer");
  expect(slug("보안 담당")).toBe("boan-damdang");
  expect(slug("접근성 리뷰어 2")).toBe("jeopgeunseong-ribyueo-2");
  expect(slug("?!")).toBe("");
});
it("puts a rule after the ones that are there", () => {
  expect(withRule("", "Never log a card number")).toBe("- Never log a card number");
  expect(withRule(undefined, " One\n\nTwo ")).toBe("- One\n  Two");
  expect(withRule("", "Be\u200b kind\u{e0041}\u202e.")).toBe("- Be kind.");
  expect(withRule("Be kind.\n- First\n\n", "Second")).toBe("Be kind.\n- First\n- Second");
});
it("knows a rule that is there already", () => {
  const rules = withRule("Be kind.\n- First", "Over\ntwo lines");
  for (const known of ["Be kind.", "First", " Over\ntwo lines"]) expect(hasRule(rules, known)).toBe(true);
  for (const other of ["Second", "", " "]) expect(hasRule(rules, other)).toBe(false);
});

describe("repositories that are changed together", () => {
  const v = {
    run: { repository: "shop" },
    repository: { name: "Shop" },
    along: [
      { id: "common", folder: "common-lib", repository: { name: "Common" } },
      { id: "design", folder: "design", repository: { name: "Design" } },
    ],
    pipeline: { steps: [{ id: "pr" }, { id: "checks" }, { id: "merge" }] },
    steps: [
      { step: "pr", status: "done", stale: 1, output: { all: [{ repository: "design", url: "https://old" }] } },
      {
        step: "pr",
        status: "done",
        stale: 0,
        output: {
          all: [
            { repository: "common", url: "https://a", number: 1 },
            { repository: "shop", url: "https://b" },
          ],
        },
      },
      {
        step: "checks",
        status: "done",
        stale: 0,
        output: {
          all: [
            { repository: "common", passed: 2 },
            { repository: "shop", failed: "too old" },
          ],
        },
      },
    ],
    parts: { merge: [{ repository: "common", merged: true }] },
  } as unknown as RunView;

  it("says where a file is, and what a list shows", () => {
    expect(placeOf("../common-lib/src/a.ts")).toEqual({ folder: "common-lib", rest: "src/a.ts" });
    expect(placeOf("src/a.ts")).toEqual({ folder: "", rest: "src/a.ts" });
    expect(repositoryAt(v, "common-lib")).toEqual({ id: "common", name: "Common" });
    expect(repositoryAt(v, "")).toEqual({ id: "shop", name: "Shop" });
    expect([together("shop"), together("shop", ["a"]), together("shop", ["a", "b"])]).toEqual([
      "shop",
      "shop + a",
      "shop +2",
    ]);
  });
  it("lists the pull requests in the order of merging, with the newest that is known of each", () => {
    const [common, design, shop] = partsOf(v);
    expect([common.name, common.merged, common.url]).toEqual(["Common", true, "https://a"]);
    // One where nothing has changed stays in the list. It would be odd if it vanished.
    expect([design.name, design.url]).toEqual(["Design", undefined]);
    expect([shop.name, shop.failed]).toEqual(["Shop", "too old"]);
    expect(partsOf({ ...v, along: [] })).toEqual([]);
  });
});
