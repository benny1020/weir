// What a person sees when an agent cannot reach its model, or a review does not come to an end.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import test from "node:test";
import { open, until } from "./lib.mjs";

/** A `claude` that always says the same. The window only ever sees what the core makes of it. */
async function saying(result, more = {}) {
  const w = await open({
    env: (dir) => {
      const bin = join(dir, "bin"),
        said = { type: "result", subtype: "success", is_error: true, session_id: "s", result, ...more };
      mkdirSync(bin);
      writeFileSync(join(bin, "claude"), `#!/bin/sh\ncat > /dev/null\necho '${JSON.stringify(said)}'\n`);
      chmodSync(join(bin, "claude"), 0o755);
      return { PATH: `${bin}${delimiter}${process.env.PATH}`, HOME: dir };
    },
  });
  const path = join(w.dir, "shop");
  mkdirSync(path);
  writeFileSync(join(path, "a.txt"), "a\n");
  const git = (...args) =>
    execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]);
  git("init", "-q", "-b", "main");
  git("add", "-A");
  git("commit", "-q", "-m", "first");
  await w.call("repositories.save", {
    id: "shop",
    repository: { name: "shop", path, base: "main", commands: { test: "true" } },
  });
  const { run } = await w.call("runs.start", {
    pipeline: "claude-code-team",
    repository: "shop",
    request: "x",
    title: "x",
  });
  const wait = await until("it waits for a person", async () => (await w.call("runs.get", { id: run })).wait);
  await w.go(`/inbox/${wait.id}`);
  return { ...w, wait, run };
}

for (const [what, said, more, words, command] of [
  [
    "sign-in",
    "Failed to authenticate.",
    { api_error_status: 401 },
    /Claude Code 로그인이 없거나 만료됐습니다/,
    "claude auth login",
  ],
  ["quota", "You've hit your usage limit. It resets at 11:44 AM.".replace("'", "’"), {}, /사용 한도를 다 썼습니다/],
  ["model", "The model claude-opus-9 may not have access.", {}, /모델을 쓸 수 없습니다/, "claude update"],
])
  test(`an agent that is stopped by its ${what} says what helps`, async () => {
    const w = await saying(said, more);
    const { page: p, call } = w;
    try {
      assert.equal(w.wait.payload.need, what);
      await p.getByText(words).waitFor();
      if (command) await p.getByText(command, { exact: true }).waitFor();
      else await p.getByText("풀리는 때: 11:44 AM.").waitFor();
      if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-${what}.png` });
      // Nothing was tried again in vain, and it can be from here.
      assert.equal((await call("runs.get", { id: w.run })).agent_runs.length, 1);
      await w.button("이 스텝 다시 하기").click();
      await until("it was tried again", async () => (await call("runs.get", { id: w.run })).agent_runs.length === 2);
      assert.deepEqual(w.problems, []);
    } finally {
      await w.close();
    }
  });

test("a review that keeps saying no is sent back with what it found", async () => {
  const no = {
    result: {
      title: "Review",
      conclusion: "The list can be empty.",
      body: "",
      verdict: "fail",
      findings: [{ text: "An empty list is refunded", severity: "must", file: "a.txt", line: 1 }],
    },
  };
  const made = { result: { title: "Made", conclusion: "Made.", body: "Done.", verdict: "none" } };
  const w = await open({
    env: (dir) => {
      writeFileSync(
        join(dir, "answers.json"),
        JSON.stringify({ make: [made], look: [no, no, { result: { ...no.result, verdict: "pass", findings: [] } }] }),
      );
      return { WEIR_DEMO_SCRIPT: join(dir, "answers.json") };
    },
  });
  const { page: p, call } = w;
  try {
    for (const id of ["maker", "looker"]) await call("agents.save", { id, text: `name: ${id}\nrunner: demo\n` });
    const text = `version: 1
name: Twice
triggers: [{ use: core/manual }]
steps:
  - { id: make, name: 만들기, use: core/agent, agents: [maker@1] }
  - { id: look, name: 검사, use: core/agent, agents: [looker@1], on_fail: { back_to: make, max: 1 } }
`;
    await call("pipelines.create", { id: "twice", template: "blank" });
    await call("pipelines.save", { id: "twice", text });
    await call("pipelines.deploy", { id: "twice" });
    const { run } = await call("runs.start", { pipeline: "twice", request: "x", title: "x" });
    const get = () => call("runs.get", { id: run });
    const wait = await until("it asks a person", async () => (await get()).wait);
    await w.go(`/inbox/${wait.id}`);
    await p.getByText("An empty list is refunded").waitFor();
    await p.getByText("위의 내용은 돌려보낼 때 함께 전달되니").waitFor();
    await p.getByText("자동으로 1번 돌려보냈지만").waitFor();
    // The way over the map says so as well.
    await w.button("다른 방법").click();
    await p.getByRole("menuitem", { name: /다른 스텝으로 돌아가기/ }).click();
    await p.getByText('"검사"에서 나온 지적은 함께 전달됩니다.').waitFor();
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-back.png` });
    await p.keyboard.press("Escape");
    await w.button("만들기부터 다시 하기").click();
    await until("it is done", async () => (await get()).run.status === "done");
    const last = (await get()).agent_runs.filter((a) => a.step === "make").at(-1);
    assert.match((await call("agent_runs.get", { id: last.id })).prompt, /An empty list is refunded/);
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
