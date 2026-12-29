// Building a pipeline: the map, the form and the YAML are the same thing.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { open, until } from "./lib.mjs";

test("a pipeline is made from a template, changed on the map, and deployed", async () => {
  const w = await open();
  const { page: p, button: b, call } = w;
  try {
    await call("demo");
    await p.reload();
    await w.go("/pipelines");
    await b("새 파이프라인").click();
    const dialog = p.getByRole("dialog");
    for (const name of [
      "OpenAI 하네스 방식",
      "OpenAI Symphony 방식",
      "Anthropic 개발 프로세스",
      "Claude Code 팀 방식",
      "Anthropic 문서 단계 방식",
    ])
      await dialog.getByText(name).first().waitFor();
    await dialog.getByText("OpenAI 하네스 방식").first().click();
    await dialog.getByRole("button", { name: "이 방식으로 만들기" }).click();
    const id = await until("the editor opens", async () => /pipelines\/(.+)$/.exec(p.url())?.[1]);
    const text = async () => (await call("pipelines.get", { id })).text;
    const steps = async () => (await call("pipelines.get", { id })).pipeline.steps.map((s) => s.use);
    const count = (await steps()).length;

    // Add an approval on the map.
    await b(/다음에 넣기/).click();
    await p.getByText("사람 승인", { exact: true }).click();
    await until("the step is in the file", async () => (await steps()).length === count + 1);
    assert.equal((await steps())[1], "core/approval");

    // Rename it in the form, and find the name in the YAML.
    const name = p.getByLabel("이름", { exact: true });
    await name.fill("방향 확인");
    await name.press("Enter");
    await until("the name is in the file", async () => (await text()).includes("방향 확인"));
    await b("YAML").click();
    const yaml = p.getByLabel(/YAML/).last();
    assert.ok((await yaml.inputValue()).includes("방향 확인"));

    // A mistake in the YAML names its line, and nothing broken is deployed.
    const good = await yaml.inputValue();
    await yaml.fill(good.replace("use: core/approval", "use: core/aproval"));
    await p
      .getByText(/core\/aproval/)
      .last()
      .waitFor();
    await until("it cannot be deployed", async () => b("배포", { exact: true }).isDisabled());
    // Back again at every moment of checking and saving, and it always ends up right.
    for (const ms of [0, 60, 215, 225, 240, 260, 300]) {
      await yaml.fill(good.replace("use: core/approval", "use: core/aproval"));
      await p.waitForTimeout(ms);
      await yaml.fill(good);
      await until("it is right again", async () => !(await b("배포", { exact: true }).isDisabled()));
      await until("the right one is saved", async () => (await text()) === good);
    }
    await b("배포", { exact: true }).click();
    await until("it is deployed", async () => (await call("pipelines.get", { id })).number === 1);

    // What everybody uses changes only after a look at what is different, and there is a way back.
    const last = p.getByRole("dialog");
    await yaml.fill(good.replace("name: 방향 확인", "name: 방향 정하기"));
    await until("it can be deployed", async () => !(await b("배포", { exact: true }).isDisabled()));
    await b("배포", { exact: true }).click();
    await last.getByText("방향 정하기").waitFor();
    await last.getByRole("button", { name: "v2로 배포" }).click();
    await p.getByText("v2로 배포했습니다.", { exact: false }).waitFor();
    await b("v1로 되돌리기").click();
    await until("the first one is back", async () => {
      const now = await call("pipelines.get", { id });
      return now.number === 3 && now.text === good && now.deployed === good;
    });
    assert.equal(await yaml.inputValue(), good);

    // Undo goes back.
    await b("지도").click();
    await p.getByRole("button", { name: /^방향 확인, / }).click();
    await b("스텝 빼기").click();
    await until("the step is gone", async () => (await steps()).length === count);
    await p.keyboard.press("Escape");
    await p.evaluate(() => document.activeElement?.blur());
    await p.keyboard.press("Meta+z");
    await until("the step is back", async () => (await steps()).length === count + 1);
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("a pipeline travels between two computers as a file", async () => {
  const [here, there] = await Promise.all([open(), open()]);
  try {
    await Promise.all([here.call("demo"), there.call("demo")]);
    await here.call("pipelines.create", { id: "mine", template: "claude-code-team", repository: "demo-shop" });
    const agent = (await here.call("agents.get", { id: "developer", version: 1 })).text;
    await here.call("agents.save", { id: "developer", text: agent.replace("max_lines: 1500", "max_lines: 700") });
    const own = (await here.call("pipelines.get", { id: "mine" })).text;
    await here.call("pipelines.save", { id: "mine", text: own.replaceAll("developer@1", "developer@2") });
    const file = join(here.dir, "mine.zip");
    await here.call("pipelines.export", { id: "mine", all: true, to: file });
    assert.ok(!readFileSync(file).includes("sk-"));

    const { page: p, button: b } = there;
    await p.reload();
    await there.go("/pipelines");
    await b("가져오기").click();
    await p.locator('input[type="file"]').setInputFiles(file);
    await p.getByText("함께 가져옴").first().waitFor();
    await p
      .getByRole("dialog")
      .getByRole("button", { name: /가져오기/ })
      .click();
    const id = await until("the editor opens", async () => /pipelines\/(.+)$/.exec(p.url())?.[1]);
    const got = await there.call("pipelines.get", { id });
    assert.ok(!got.number, "an import is a draft");
    assert.ok(got.text.includes("developer@2"));
    assert.ok((await there.call("agents.get", { id: "developer", version: 2 })).text.includes("max_lines: 700"));

    // Something that is not a pipeline is refused with a reason.
    writeFileSync(join(here.dir, "bad.yml"), "version: 1\nname: x\nstpes: []\n");
    await there.go("/pipelines");
    await b("가져오기").click();
    await p.locator('input[type="file"]').setInputFiles(join(here.dir, "bad.yml"));
    await p.getByText(/3번째 줄/).waitFor();
    assert.deepEqual([...here.problems, ...there.problems], []);
  } finally {
    await Promise.all([here.close(), there.close()]);
  }
});

test("the repository of a new pipeline is chosen and never guessed", async () => {
  const w = await open();
  const { page: p, button: b, call } = w;
  try {
    for (const name of ["billing-api", "order-service"]) {
      const path = join(w.dir, name);
      mkdirSync(path);
      const git = (...args) =>
        execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]);
      git("init", "-q", "-b", "main");
      git("commit", "-q", "--allow-empty", "-m", "first");
      await call("repositories.save", {
        id: name,
        repository: { name, path, base: "main", commands: { test: "true" } },
      });
    }
    const dialog = p.getByRole("dialog"),
      where = dialog.getByLabel("어느 레포지토리에서 일하나요?"),
      make = dialog.getByRole("button", { name: "이 방식으로 만들기" });
    const made = async () => {
      await make.click();
      const id = await until("the editor opens", async () => /pipelines\/(.+)$/.exec(p.url())?.[1]);
      return { id, text: (await call("pipelines.get", { id })).text };
    };
    // The button for adding one stands beside the field and is as high as it, whatever is chosen.
    const level = async () => {
      const [field, add] = await Promise.all(
        [where, dialog.getByRole("button", { name: "레포지토리 추가" })].map((x) => x.boundingBox()),
      );
      assert.ok(Math.abs(field.y - add.y) < 6 && Math.abs(field.height - add.height) < 6, JSON.stringify([field, add]));
      assert.ok(add.width < 180, `it is ${add.width} wide`);
    };
    const begin = async () => {
      await w.go("/pipelines");
      await b("새 파이프라인").click();
      await where.waitFor();
    };

    // With two of them nothing is made until somebody has said for which one.
    await begin();
    assert.equal(await where.inputValue(), "");
    assert.ok(await make.isDisabled());
    await dialog.getByRole("button", { name: "먼저 레포지토리를 골라 주세요" }).click();
    assert.ok(await where.evaluate((el) => el === document.activeElement));
    await level();
    await where.selectOption({ label: "모든 레포지토리 (시작할 때 고름)" });
    await level();
    await where.selectOption({ label: "order-service" });
    const one = await made();
    assert.equal(one.id, "order-service-development");
    assert.match(one.text, /^repository: order-service$/m);

    // An empty one can have a repository as well, any of them, or none.
    for (const [label, line] of [
      ["billing-api", /^repository: billing-api$/m],
      ["모든 레포지토리 (시작할 때 고름)", /^repository: any$/m],
      ["없음 (코드를 쓰지 않는 일)", undefined],
    ]) {
      await begin();
      await dialog.getByRole("button", { name: /빈 파이프라인/ }).click();
      await where.selectOption({ label });
      const { text } = await made();
      if (line) assert.match(text, line);
      else assert.ok(!text.includes("repository:"), text);
    }
    // Work on code is never without one, also when that was chosen for something else before.
    await begin();
    await dialog.getByRole("button", { name: /빈 파이프라인/ }).click();
    await where.selectOption({ label: "없음 (코드를 쓰지 않는 일)" });
    await dialog.getByRole("button", { name: /OpenAI 하네스 방식/ }).click();
    assert.ok(await make.isDisabled());

    // From the page of a repository it is for that one, and only that time.
    await p.keyboard.press("Escape");
    await w.go("/repositories/billing-api");
    await p.getByRole("complementary").getByRole("button", { name: "더하기" }).click();
    await where.waitFor();
    assert.equal(await where.inputValue(), "billing-api");
    await p.keyboard.press("Escape");
    await begin();
    assert.equal(await where.inputValue(), "");

    // Also when somebody went away without closing the window, and when the repository is gone by then.
    const add = async () => {
      await w.go("/repositories/billing-api");
      await p.getByRole("complementary").getByRole("button", { name: "더하기" }).click();
      await where.waitFor();
    };
    await add();
    await p.goBack();
    await p.getByRole("complementary").waitFor();
    await w.go("/pipelines");
    await b("새 파이프라인").waitFor();
    assert.equal(await dialog.count(), 0, "it opened by itself");
    await add();
    rmSync(join(w.dir, "home/repositories/billing-api.yml"));
    await p.evaluate(() => window.dispatchEvent(new Event("focus")));
    await until("it is not chosen any more", async () => (await where.inputValue()) !== "billing-api");
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
