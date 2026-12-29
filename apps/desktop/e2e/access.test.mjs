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

    // A new key can be used at once. A second one with a name that gives no short name gets its own.
    for (const name of ["사내 게이트웨이", "예비 키"]) {
      await claude.getByRole("button", { name: "API 키 추가" }).click();
      const dialog = p.getByRole("dialog");
      await dialog.getByLabel("이름", { exact: true }).fill(name);
      assert.equal(await dialog.getByRole("button", { name: "저장하고 이걸로 일하기" }).isEnabled(), false);
      await dialog.getByLabel("API 키").fill("not-a-real-key");
      await dialog.getByRole("button", { name: name === "예비 키" ? "저장만" : "저장하고 이걸로 일하기" }).click();
      await dialog.waitFor({ state: "detached" });
    }
    await until("the key is used", async () => (await used()) === "claude");
    assert.equal(await way(/사내 게이트웨이/).isChecked(), true);
    assert.deepEqual(
      (await call("connections.list")).map((c) => c.connection.id),
      ["claude", "claude-2"],
    );

    // Codex is left alone, and an agent can go its own way.
    assert.equal(await p.getByRole("region", { name: "Codex" }).getByRole("radio").first().isChecked(), true);
    await w.go("/agents/developer");
    await p.getByText("세부 설정").click();
    const choice = p.getByLabel("모델 연결");
    assert.match(await choice.innerText(), /설정대로 \(사내 게이트웨이\)/);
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
