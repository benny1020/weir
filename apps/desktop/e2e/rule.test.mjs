// What a review found becomes a rule, for one agent and for the team, and the next run follows it.
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { open, until } from "./lib.mjs";

const FOUND = "An empty list is refunded";

test("a finding becomes a rule that the next run follows", async () => {
  const no = {
    title: "Review",
    conclusion: "The list can be empty.",
    body: "",
    verdict: "fail",
    findings: [
      { text: FOUND, severity: "must", file: "a.txt", line: 1 },
      { text: "Nothing is refunded and nobody hears of it", severity: "should", file: "a.txt", line: 2 },
    ],
  };
  const made = { result: { title: "Made", conclusion: "Made.", body: "Done.", verdict: "none" } };
  const w = await open({
    env: (dir) => {
      const answers = { make: [made], look: [{ result: no }] };
      writeFileSync(join(dir, "answers.json"), JSON.stringify(answers));
      return { WEIR_DEMO_SCRIPT: join(dir, "answers.json") };
    },
  });
  const { page: p, call } = w;
  try {
    for (const id of ["maker", "looker"])
      await call("agents.save", { id, text: `name: ${id} # as it is\nrunner: demo\n` });
    const text = `version: 1
name: Twice
triggers: [{ use: core/manual }]
steps:
  - { id: make, name: 만들기, use: core/agent, agents: [maker@1] }
  - { id: look, name: 검사, use: core/agent, agents: [looker@1], on_fail: { back_to: make, max: 0 } }
`;
    await call("pipelines.create", { id: "twice", template: "blank" });
    await call("pipelines.save", { id: "twice", text });
    await call("pipelines.deploy", { id: "twice" });
    const start = async () => {
      const { run } = await call("runs.start", { pipeline: "twice", request: "x", title: "x" });
      return until("it asks a person", async () => (await call("runs.get", { id: run })).wait);
    };
    const told = async (run) => {
      const { agent_runs: all } = await call("runs.get", { id: run });
      return (await call("agent_runs.get", { id: all.find((a) => a.step === "make").id })).system;
    };
    const first = await start();
    await w.go(`/inbox/${first.id}`);
    const dialog = p.getByRole("dialog");
    const keep = async (rule, who) => {
      await p.getByRole("button", { name: "규칙으로 남기기" }).first().click();
      assert.ok((await dialog.getByLabel("앞으로 지킬 규칙").inputValue()).includes("refunded"));
      await dialog.getByLabel("앞으로 지킬 규칙").fill(rule);
      await dialog.getByRole("radio", { name: who }).check();
      const agent = dialog.getByLabel("에이전트", { exact: true });
      if (await agent.isVisible()) assert.match(await agent.innerText(), /maker \(만들기\)/);
      if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-rule.png` });
      await dialog.getByRole("button", { name: "규칙 저장" }).click();
      await dialog.getByText("규칙을 저장했습니다").waitFor();
    };

    await keep("Look at empty lists", /에이전트 하나/);
    await p.getByText("규칙으로 남김").waitFor();
    await dialog.getByText("v1 → v2").waitFor();
    await dialog.getByRole("button", { name: /다시 배포/ }).click();
    await dialog.waitFor({ state: "detached" });
    const maker = await call("agents.get", { id: "maker", version: 2 });
    assert.equal(maker.agent.instructions, "- Look at empty lists");
    assert.ok(maker.text.includes("# as it is"), "the rest of the file stays as somebody wrote it");
    const now = await call("pipelines.get", { id: "twice" });
    assert.ok(now.text.includes("maker@2") && now.text.includes("looker@1"), now.text);

    // For the team it is asked which of the deployed pipelines take it over now.
    await keep("Never refund nothing", /팀 전체/);
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-deploy.png` });
    await dialog.getByLabel("Twice").waitFor();
    await dialog.getByRole("button", { name: /다시 배포/ }).click();
    await dialog.waitFor({ state: "detached" });

    const second = await start();
    assert.doesNotMatch(await told(first.run_id), /Look at empty lists|Never refund nothing/);
    const system = await told(second.run_id);
    assert.ok(system.includes("- Look at empty lists") && system.includes("- Never refund nothing"), system);

    // Said twice, it is not kept twice.
    await w.go(`/inbox/${second.id}`);
    await p.getByRole("button", { name: "규칙으로 남기기" }).first().click();
    await dialog.getByLabel("앞으로 지킬 규칙").fill("Never refund nothing");
    await dialog.getByRole("radio", { name: /팀 전체/ }).check();
    await dialog.getByText("이미 있는 규칙입니다").waitFor();
    assert.ok(await dialog.getByRole("button", { name: "규칙 저장" }).isDisabled());
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
