// Agents: a harness made in the form is what the engine enforces.
import assert from "node:assert/strict";
import test from "node:test";
import { open, until } from "./lib.mjs";

test("a harness is set in the form, saved as a new version and moved into the pipelines", async () => {
  const w = await open();
  const { page: p, button: b, call } = w;
  try {
    await call("demo");
    await call("pipelines.create", { id: "own", template: "openai-harness", repository: "demo-shop" });
    const used = (await call("agents.list")).find((a) => a.id === "developer").used;
    assert.ok(
      used.some((u) => u.pipeline === "own"),
      "the template uses the developer",
    );
    await p.reload();
    await w.go("/agents/developer");

    // What matters is in sight. The rest is one press away, and a line says what differs from the defaults.
    const harness = p.getByRole("region", { name: "하네스" });
    assert.equal(await harness.getByRole("button", { name: "테스트" }).getAttribute("aria-pressed"), "true");
    assert.equal(await p.getByLabel("바꿀 수 있는 파일 수").count(), 0);
    await harness.getByRole("button", { name: "다른 명령" }).click();
    await harness.getByRole("button", { name: "린트" }).click();
    await p.getByText("세부 설정").click();
    await p.getByText("추론 높음, 1500줄까지").waitFor();
    const type = async (label, value) => {
      await p.getByLabel(label).fill(value);
      await p.getByLabel(label).blur();
    };
    await type("이 경로만 바꿀 수 있음", "src/**\ntest/**");
    await type("바꿀 수 있는 파일 수", "12");
    await type("시작하기 전에 돌릴 명령", "npm ci");
    await p.getByRole("button", { name: "위험", exact: true }).click();
    await p.getByRole("radio", { name: "매우 높음" }).or(b("매우 높음")).first().click();
    await b(/v2 저장/).click();

    // Pipelines keep the old version until someone moves them.
    const dialog = p.getByRole("dialog");
    await dialog.getByText("v1 → v2").first().waitFor();
    assert.ok((await call("pipelines.get", { id: "own" })).text.includes("developer@1"));
    await dialog.getByRole("button", { name: "올리기" }).click();
    await until("the pipeline moved", async () =>
      (await call("pipelines.get", { id: "own" })).text.includes("developer@2"),
    );

    const { agent } = await call("agents.get", { id: "developer", version: 2 });
    assert.equal(agent.effort, "xhigh");
    assert.deepEqual(agent.harness.allow_paths, ["src/**", "test/**"]);
    assert.deepEqual(agent.harness.before, ["npm ci"]);
    assert.equal(agent.harness.max_files, 12);
    assert.equal(agent.harness.max_rounds, 3, "what was not touched stays");
    assert.deepEqual(
      agent.harness.checks.map((c) => c.run),
      ["${{ repository.commands.test }}", "./scripts/check.sh"],
    );
    assert.ok(agent.harness.require.includes("risks"));
    assert.equal((await call("agents.get", { id: "developer", version: 1 })).agent.effort, "high");
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("a new agent gets its own context, tools and MCP server", async () => {
  const w = await open();
  const { page: p, button: b, call } = w;
  try {
    await w.go("/agents");
    await b("새 에이전트").click();
    const dialog = p.getByRole("dialog");
    await dialog.getByLabel("이름", { exact: true }).fill("A11y reviewer");
    await dialog.getByRole("button", { name: "만들기" }).click();
    await until("it opens", async () => p.url().endsWith("a11y-reviewer"));

    await p.getByRole("button", { name: "더하기" }).first().click();
    await p.getByLabel("이름", { exact: true }).last().fill("Glossary");
    await p.getByLabel("내용").fill("An order is never called a purchase.");
    await b("넣기", { exact: true }).click();
    await p.getByText("세부 설정").click();
    await b("연결", { exact: true }).click();
    await p.getByLabel("이름", { exact: true }).last().fill("jira");
    await p.getByLabel("명령이나 주소").fill("npx -y my-jira-mcp");
    await p.getByRole("button", { name: "연결", exact: true }).last().click();
    await p.getByLabel(/^쓸 수 있는 도구/).fill("get_issue");
    await p.getByLabel(/^쓸 수 있는 도구/).blur();
    await b(/v2 저장/).click();
    const { agent } = await until("it is saved", () => call("agents.get", { id: "a11y-reviewer", version: 2 }));
    assert.equal(agent.context[0].text, "An order is never called a purchase.");
    assert.deepEqual(agent.mcp.jira, { command: "npx", args: ["-y", "my-jira-mcp"], allow: ["get_issue"] });

    // The words are in what it will be told.
    await b("저장됨").waitFor();
    await p.getByText("실제로 전달될 내용").click();
    await p.getByRole("button", { name: /^Glossary/ }).click();
    await p.getByText("An order is never called a purchase.").first().waitFor();
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("what is typed can be saved with the next press", async () => {
  const w = await open();
  const { page: p, call } = w;
  try {
    await w.go("/agents/architect");
    const words = p.getByLabel("지침", { exact: true });
    await words.press("Meta+ArrowDown");
    await p.getByLabel("에이전트 이름").fill("설계 담당");
    await words.press("Meta+ArrowDown");
    await words.pressSequentially("새 규칙 하나.\n그리고 ", { delay: 5 });
    // The button is ready while the cursor is still in the text, and the text stays as it was typed.
    const save = p.getByRole("button", { name: "v2 저장" });
    await save.waitFor();
    assert.ok((await words.inputValue()).endsWith("새 규칙 하나.\n그리고 "));
    // Somebody looks at another agent first. The list says that something was left behind.
    await p
      .getByRole("button", { name: /^개 개발자|^개발자|개발자/ })
      .first()
      .click();
    await p.getByTitle("저장 안 됨").waitFor();
    await w.go("/agents/architect");
    await save.click();
    const { agent } = await until("it is saved", () => call("agents.get", { id: "architect", version: 2 }));
    assert.equal(agent.name, "설계 담당");
    assert.match(agent.instructions, /새 규칙 하나\.\n그리고\n$/);
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("an answer that comes late takes nothing back that was pressed since", async () => {
  const w = await open();
  const { page: p, call } = w;
  try {
    // The first look at the file takes longer than somebody needs for two presses.
    let first = true;
    await p.route("**/api/call", async (route) => {
      const slow = first && route.request().postDataJSON().method === "agents.check";
      if (slow) first = false;
      if (slow) await new Promise((r) => setTimeout(r, 900));
      await route.continue();
    });
    await w.go("/agents/developer");
    const harness = p.getByRole("region", { name: "하네스" });
    await until("the first look is on its way", async () => !first);
    await harness.getByRole("button", { name: "다른 명령" }).click();
    await p.waitForTimeout(1000);
    await harness.getByRole("button", { name: "린트" }).click();
    await p.getByRole("button", { name: /v2 저장/ }).click();
    const saved = () => call("agents.get", { id: "developer", version: 2 }).catch(() => undefined);
    await until("it is saved", async () => !!(await saved()));
    const { agent } = await saved();
    assert.deepEqual(
      agent.harness.checks.map((c) => c.run),
      ["${{ repository.commands.test }}", "./scripts/check.sh"],
    );
  } finally {
    await w.close();
  }
});
