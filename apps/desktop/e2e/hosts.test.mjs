// A repository on a GitLab of a company: it is not known, somebody chooses it, and one press saves all of it.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { open, until } from "./lib.mjs";

test("a GitLab of one's own is connected from the page of a repository", async () => {
  const w = await open();
  const { page: p, call } = w;
  try {
    const path = join(w.dir, "shop");
    mkdirSync(path);
    const git = (...args) =>
      execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]);
    git("init", "-q", "-b", "main");
    git("commit", "-q", "--allow-empty", "-m", "first");
    git("remote", "add", "origin", "git@code.example.com:team/shop.git");
    const commands = { test: "true" };
    await call("repositories.save", { id: "shop", repository: { name: "shop", path, base: "main", commands } });
    const gitlab = async () => (await call("extensions.list")).extensions.find((x) => x.name === "gitlab");

    await w.go("/repositories/shop");
    await p.getByText("GitHub인지 GitLab인지 알 수 없습니다").waitFor();
    // Only the command for the tests is asked for.
    await p.getByLabel("테스트", { exact: true }).waitFor();
    assert.ok(!(await p.getByLabel("빌드", { exact: true }).isVisible()));

    await p.getByLabel("코드 저장소").selectOption({ label: "GitLab" });
    assert.equal(await p.getByLabel("GitLab 주소").inputValue(), "https://code.example.com");
    // The button of the page is the one that people press. The token must not be lost by that.
    await p.getByLabel("액세스 토큰").fill("glpat-typed");
    await w.button("저장", { exact: true }).click();
    await p.getByText("GitLab 연결 저장됨: https://code.example.com").waitFor();
    await p.getByText("team/shop에 MR을 만듭니다").waitFor();
    assert.ok((await gitlab()).secrets[0].saved);
    assert.equal((await gitlab()).values.url, "https://code.example.com");
    await w.button("저장됨", { exact: true }).waitFor();
    // By now the address alone says which it is.
    assert.equal((await call("repositories.get", { id: "shop" })).hosts.found, "gitlab");

    // Without https somebody has to say yes, whichever button is pressed.
    await w.button("고치기").click();
    await p.getByLabel("GitLab 주소").fill("http://code.example.com");
    const connect = p.getByRole("button", { name: "GitLab 연결" });
    await p.getByText("위의 확인란에 표시해야 합니다").waitFor();
    assert.ok(await connect.isDisabled());
    await p.getByLabel(/암호화되지 않고 전송됩니다/).check();
    await connect.click();
    await until("it is saved", async () => (await gitlab()).values.url === "http://code.example.com");
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("a number that cannot be used is not shown as if it were", async () => {
  const w = await open();
  const { page: p, call } = w;
  try {
    await w.go("/settings/general");
    const runs = p.getByLabel("동시에 도는 실행");
    for (const [typed, holds] of [
      ["999", "32"],
      ["", "32"],
      ["3", "3"],
    ]) {
      await runs.fill(typed);
      await runs.press("Tab");
      assert.equal(await runs.inputValue(), holds);
      await until(`${holds} is saved`, async () => (await call("settings.get")).settings.max_runs === Number(holds));
    }
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
