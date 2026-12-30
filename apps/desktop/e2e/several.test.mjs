// An app and the library that it uses: chosen at the start, looked at together, and merged one after the other.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { open, until } from "./lib.mjs";

const root = new URL("../../../", import.meta.url);

/** A place that keeps code and only says yes. The checks of the app fail until the library is published. */
function host(w) {
  const dir = join(w.dir, "home/extensions/acme/1.0.0");
  mkdirSync(dir, { recursive: true });
  const steps = readFileSync(new URL("crates/weir-core/src/host.yml", root), "utf8").split("\nsteps:")[1];
  writeFileSync(
    join(dir, "extension.yml"),
    `api: 1\nname: acme\nversion: 1.0.0\nrun: [node, main.mjs]\nprovides: [host]\n\nsteps:${steps}\n`,
  );
  writeFileSync(
    join(dir, "main.mjs"),
    `import { existsSync } from "node:fs";
import { createInterface } from "node:readline";
const line = await new Promise((r) => createInterface({ input: process.stdin }).once("line", r));
const { id, method, params } = JSON.parse(line),
  name = params.run.dir.split("/").at(-1),
  said =
    method === "run:checks" && name === "shop" && !existsSync(${JSON.stringify(join(w.dir, "published"))})
      ? { error: { message: "These checks failed:\\n- build: common 2.0 is not there" } }
      : { result: { output: { number: name === "shop" ? 48 : 12, url: "https://code.example.com/" + name, passed: 3, merged: method === "run:merge" } } };
console.log(JSON.stringify({ id, ...said }));
process.exit(0);
`,
  );
}
const PIPELINE = `version: 1
name: 앱과 공통 모듈
repository: any
triggers: [{ use: core/manual }]
steps:
  - { id: make, name: 만들기, use: core/command, writes: code, with: { run: "\${{ repository.commands.make }}" } }
  - { id: test, name: 테스트, use: core/command, with: { run: "\${{ repository.commands.test }}", secrets: { KEY: registry } } }
  - { id: pr, name: PR, use: host/pr@1, when: "\${{ repository.host }}" }
  - { id: checks, name: 검사, use: host/checks@1, when: "\${{ repository.host }}" }
  - { id: ok, name: 최종 승인, use: core/approval, undo_window: 0 }
  - { id: merge, name: 병합, use: host/merge@1, when: "\${{ repository.host }}" }
`;

test("an app is changed together with the library that it uses", async () => {
  const w = await open();
  const { page: p, call } = w;
  if (process.env.QUICK) p.setDefaultTimeout(5000);
  try {
    host(w);
    const add = async (name, commands) => {
      const path = join(w.dir, name);
      mkdirSync(join(path, "src"), { recursive: true });
      writeFileSync(join(path, "src/a.txt"), "old\n");
      const git = (...args) =>
        execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]);
      git("init", "-q", "-b", "main");
      git("add", "-A");
      git("commit", "-q", "-m", "first");
      await call("repositories.save", { id: name, repository: { name, path, base: "main", commands, host: "acme" } });
      return path;
    };
    const make = "echo new > src/a.txt && echo more > src/b.txt";
    await add("shop", { test: "grep new ../common/src/a.txt", make });
    await call("secrets.set", { name: "registry", value: "of-the-registry" });
    await call("pipelines.create", { id: "both", text: PIPELINE });
    const { reach } = await call("pipelines.get", { id: "both" });
    await call("pipelines.deploy", { id: "both", agreed: reach });

    // With one repository there is nothing to add.
    await w.go("/start/both");
    await p.getByLabel("어느 레포지토리에서 할까요?").waitFor();
    const more = w.button("같이 고칠 레포지토리");
    assert.equal(await more.count(), 0);

    await add("common", { make });
    await add("design", { test: "true", make });
    await p.reload();
    await p.getByLabel("무엇이 바뀌면 좋겠나요?").fill("주문에 선물 포장을 더해 주세요");
    await p.getByLabel("어느 레포지토리에서 할까요?").selectOption("shop");
    await more.click();
    const rows = p.getByRole("combobox", { name: "같이 고칠 레포지토리" });
    // The one that the work is about cannot be added to itself.
    assert.deepEqual(await rows.first().locator("option").allTextContents(), [
      "레포지토리를 고르세요",
      "common",
      "design",
    ]);
    // One that is not chosen yet is in nobody's way.
    assert.ok(await w.button("시작", { exact: true }).isEnabled());
    await rows.first().selectOption("common");
    await p.getByText("common에 test 명령이 없습니다. 더해야 시작할 수 있습니다.").waitFor();
    assert.ok(await w.button("시작", { exact: true }).isDisabled());
    await w.button("common에 test 명령을 더해야 합니다").click();
    await p.waitForURL(/#\/repositories\/common/);
    const { repository } = await call("repositories.get", { id: "common" });
    repository.commands.test = "grep new src/a.txt";
    await call("repositories.save", { id: "common", repository });
    await p.evaluate(() => window.dispatchEvent(new Event("focus")));
    await w.go("/start/both");
    // What was chosen is still there.
    assert.equal(await rows.first().inputValue(), "common");
    await p.getByText("common, shop 순서로 병합합니다.", { exact: false }).waitFor();

    // A second one, and the order in which they are merged.
    await w.button("하나 더").click();
    await rows.nth(1).selectOption("design");
    await p.getByText("common, design, shop 순서로 병합합니다.", { exact: false }).waitFor();
    // The work moves to that one, so it is no longer something beside it.
    await p.getByLabel("어느 레포지토리에서 할까요?").selectOption("design");
    await p.getByText("common, design 순서로 병합합니다.", { exact: false }).waitFor();
    assert.equal(await rows.count(), 1);
    await p.getByLabel("어느 레포지토리에서 할까요?").selectOption("shop");

    // What it gets hold of only now is said before the button.
    const opens = p.locator("section", { hasText: "common에도 전달되는 비밀값" });
    await opens.getByText("grep new src/a.txt").waitFor();
    await p.getByRole("complementary", { name: "이렇게 진행됩니다" }).getByText("레포지토리마다").first().waitFor();
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-start.png`, fullPage: true });
    await w.button("시작", { exact: true }).click();
    await p.waitForURL(/#\/runs\/\d+/);
    const id = Number(/\d+$/.exec(p.url())[0]);
    const wait = await until("it asks", async () => (await call("waits.list")).find((x) => x.run_id === id));
    assert.equal(wait.kind, "approval", JSON.stringify(wait.payload));

    // Both pull requests, and which of the checks has not passed.
    await p.getByText("shop + common", { exact: false }).first().waitFor();
    await w.go(`/inbox/${wait.id}`);
    // Whatever is looked at, it is said that a check has not passed.
    await p.getByText("shop의 검사가 아직 통과하지 못했습니다").waitFor();
    await w.button("승인하고 common부터 병합").waitFor();
    await p.getByText("무엇이 실패했나").click();
    await p.getByText("common 2.0 is not there", { exact: false }).waitFor();
    await p.getByText("바뀐 코드 4").click();
    const files = p.locator(".list section");
    assert.deepEqual(await files.locator("h4 .grow").allTextContents(), ["shop", "common"]);
    assert.deepEqual(await files.nth(1).locator(".path").allTextContents(), ["src/a.txt", "src/b.txt"]);
    await files.nth(1).getByText("src/a.txt").click();
    if (process.env.SHOT) (await p.waitForTimeout(500), await p.screenshot({ path: `${process.env.SHOT}-code.png` }));
    await p.locator(".diff").getByText("new").first().waitFor();
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-code.png` });
    await w.go(`/runs/${id}`);
    const merges = p.locator(".merges li");
    await merges.first().waitFor();
    assert.deepEqual(await merges.allInnerTexts().then((all) => all.map((x) => x.replace(/\s+/g, " "))), [
      "common PR #12 검사 통과",
      "shop PR #48 검사 실패",
    ]);
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-run.png` });

    await call("waits.decide", { id: wait.id, decision: { action: "approve" } });
    // The library is in, and the app waits for checks that can see it.
    await p.getByText("common PR #12").or(merges.first().getByText("병합됨")).first().waitFor();
    await until("it waits for the checks", async () => (await call("runs.get", { id })).run.status === "sleeping");
    assert.match(await merges.first().innerText(), /병합됨/);
    writeFileSync(join(w.dir, "published"), "");
    // Somebody has published it. Weir looks again every two minutes, and a person need not wait for that.
    await call("runs.pause", { id }).catch(() => {});
    await w.go("/runs");
    await p.getByRole("cell", { name: "shop + common" }).first().waitFor();
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
