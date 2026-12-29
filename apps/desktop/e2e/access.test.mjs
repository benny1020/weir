// The way to a model is changed in the settings, and an agent can choose for itself.
import assert from "node:assert/strict";
import test from "node:test";
import { open, until } from "./lib.mjs";

test("the app's sign-in and an API key are exchanged with one click", async () => {
  const w = await open();
  const { page: p, call } = w;
  const used = async () => (await call("connections.list")).find((c) => c.used)?.connection.id;
  try {
    await w.go("/settings/models");
    const claude = p.getByRole("region", { name: "Claude Code" });
    const way = (name) => claude.getByRole("radio", { name });
    await way(/앱 로그인/).waitFor();
    assert.equal(await way(/앱 로그인/).isChecked(), true);

    // A new key can be used at once. Files know it by a short name that people recognise.
    for (const name of ["LLM 게이트웨이", "예비 키"]) {
      await claude.getByRole("button", { name: "API 키 추가" }).click();
      const dialog = p.getByRole("dialog");
      await dialog.getByLabel("이름", { exact: true }).fill(name);
      assert.equal(await dialog.getByRole("button", { name: "저장하고 이걸로 일하기" }).isEnabled(), false);
      await dialog.getByLabel("API 키").fill("not-a-real-key");
      await dialog.getByRole("button", { name: name === "예비 키" ? "저장만" : "저장하고 이걸로 일하기" }).click();
      await dialog.waitFor({ state: "detached" });
    }
    await until("the key is used", async () => (await used()) === "llm-geiteuwei");
    assert.equal(await way(/LLM 게이트웨이/).isChecked(), true);
    assert.deepEqual(
      (await call("connections.list")).map((c) => c.connection.id),
      ["llm-geiteuwei", "yebi-ki"],
    );

    // Codex is left alone, and an agent can go its own way.
    assert.equal(await p.getByRole("region", { name: "Codex" }).getByRole("radio").first().isChecked(), true);
    await w.go("/agents/developer");
    await p.getByText("세부 설정").click();
    const choice = p.getByLabel("모델 연결");
    assert.match(await choice.innerText(), /설정대로 \(LLM 게이트웨이\)/);
    await choice.selectOption({ label: "앱 로그인" });
    await w.button(/v2 저장/).click();
    await until("the agent has chosen", async () => {
      const { agent } = await call("agents.get", { id: "developer", version: 2 }).catch(() => ({}));
      return agent?.connection === "login";
    });

    await p.keyboard.press("Escape");
    await w.go("/settings/models");
    await way(/앱 로그인/).click();
    await until("the sign-in is used again", async () => !(await used()));
    assert.ok(!(await p.content()).includes("not-a-real-key"));
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("what goes wrong is said beside the field, and in the person's language", async () => {
  const w = await open();
  const { page: p } = w;
  try {
    await w.go("/repositories");
    await p.getByLabel("폴더", { exact: true }).fill("/nowhere");
    await w.button("다음").click();
    await p.getByRole("alert").getByText("Git 레포지토리가 아닌 폴더입니다").waitFor();
    await p.getByLabel("폴더", { exact: true }).fill("/nowhere/else");
    assert.equal(await p.getByRole("alert").count(), 0);

    await w.go("/settings/models");
    await w.button("API 키 추가").first().click();
    const dialog = p.getByRole("dialog");
    await dialog.getByLabel("이름", { exact: true }).fill("LLM 게이트웨이");
    await dialog.getByLabel(/^API 키/).fill("a-key");
    await dialog.getByLabel(/^엔드포인트 주소/).fill("ftp://llm.example.com");
    await dialog.getByRole("button", { name: "저장하고 이걸로 일하기" }).click();
    await dialog.getByRole("alert").getByText("주소는 https://로 시작해야 합니다").waitFor();
    await dialog.getByLabel(/^엔드포인트 주소/).fill("https://llm.example.com");
    await dialog.getByRole("button", { name: "저장하고 이걸로 일하기" }).click();
    await p.getByText("LLM 게이트웨이로 일합니다", { exact: false }).waitFor();
  } finally {
    await w.close();
  }
});
