// The pipelines that are there from the first day: pick a repository and start.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { open } from "./lib.mjs";

test("work starts in any repository with a pipeline that is already there", async () => {
  const w = await open();
  const { page: p, call } = w;
  try {
    const ready = (await call("pipelines.list")).filter((x) => x.repository === "any" && x.number);
    assert.ok(ready.length >= 4 && ready.some((x) => x.id === "anthropic-process"));

    // Without a repository there is nowhere to work.
    await w.go("/start");
    await p.getByText("먼저 일할 레포지토리를 더해 주세요.").waitFor();
    await p.getByLabel("무엇이 바뀌면 좋겠나요?").fill("부분 환불을 추가해 주세요");
    assert.equal(await w.button("시작").isEnabled(), false);

    for (const name of ["shop", "bank"]) {
      const path = join(w.dir, name);
      mkdirSync(path);
      writeFileSync(join(path, "a.txt"), "a\n");
      const git = (...args) =>
        execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]);
      git("init", "-q", "-b", "main");
      git("add", "-A");
      git("commit", "-q", "-m", "first");
      const commands = name === "bank" ? { test: "true" } : {};
      await call("repositories.save", { id: name, repository: { name, path, base: "main", commands } });
    }
    await p.reload();
    const ways = p.getByRole("radiogroup", { name: "어떤 방식으로 할까요?" });
    // Each says what it is for, and how often it asks.
    await ways.getByRole("radio", { name: /^개발 .*사람 승인 2번/, checked: true }).waitFor();
    await ways.getByRole("radio", { name: /^Claude Code 팀 방식 .*작은 변경은 승인 없이 병합/ }).waitFor();
    assert.equal(await p.getByText("사람 승인 없이", { exact: false }).count(), 0);
    const repository = p.getByLabel("어느 레포지토리에서 할까요?");
    await repository.selectOption("shop");
    // It says what the pipeline will miss before anything is started.
    await ways.getByRole("radio", { name: /^Anthropic/ }).check();
    await p.getByRole("complementary", { name: "이렇게 진행됩니다" }).getByText("위험도별 승인").waitFor();
    await p.getByText("이 레포지토리에 test 명령이 없습니다.").waitFor();
    await p.getByLabel("무엇이 바뀌면 좋겠나요?").fill("부분 환불을 추가해 주세요");
    assert.equal(await w.button("시작").isEnabled(), false);
    // Who approves is said before it starts, and the team standard asks for every change.
    await p.getByText("위험이 낮은 변경이 사람 승인 없이 병합까지 갑니다", { exact: false }).waitFor();
    // The way there leads to the settings, and what was picked and written is still there afterwards.
    await w.button("레포지토리에 test 명령을 더해야 합니다").click();
    await p.waitForURL(/#\/repositories\/shop/);
    await w.go("/start");
    await ways.getByRole("radio", { name: /^Anthropic/, checked: true }).waitFor();
    assert.equal(await p.getByLabel("무엇이 바뀌면 좋겠나요?").inputValue(), "부분 환불을 추가해 주세요");
    await repository.selectOption("bank");
    await p.getByText("이 레포지토리에 test 명령이 없습니다.").waitFor({ state: "detached" });

    // The request is looked at and not sent on: these agents are real ones.
    let sent;
    await p.route("**/api/call", async (route) => {
      const { method, params } = route.request().postDataJSON();
      if (method !== "runs.start") return route.continue();
      sent = params;
      await route.fulfill({ json: { ok: { run: 1 } } });
    });
    await p.getByLabel("무엇이 바뀌면 좋겠나요?").fill("부분 환불을 추가해 주세요");
    if (process.env.SHOT) await p.screenshot({ path: process.env.SHOT });
    await w.button("시작").click();
    await p.waitForURL(/#\/runs\/1/);
    assert.deepEqual([sent.pipeline, sent.repository], ["anthropic-process", "bank"]);
  } finally {
    await w.close();
  }
});
