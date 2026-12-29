// A repository on a self-hosted GitLab: it is not known, somebody chooses it, and one press saves all of it.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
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

    // A name with "gitlab" in it is known at once. Its address is still not gitlab.com.
    git("remote", "set-url", "origin", "git@gitlab.example.com:team/shop.git");
    await w.go("/repositories/shop");
    await p.getByText("자동 (GitLab)").waitFor({ state: "attached" });
    assert.equal(await p.getByLabel("GitLab 주소").inputValue(), "https://gitlab.example.com");
    git("remote", "set-url", "origin", "git@code.example.com:team/shop.git");
    // Somebody comes back from the terminal.
    await p.evaluate(() => window.dispatchEvent(new Event("focus")));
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

    // Another server than the one that is set up is said, and is no error: SSH can have a name of its own.
    git("remote", "set-url", "origin", "git@gitlab.example.com:team/shop.git");
    await p.evaluate(() => window.dispatchEvent(new Event("focus")));
    await p.getByText("Git 주소는 gitlab.example.com입니다. 같은 GitLab이면 그대로 두세요").waitFor();
    await p.getByText("code.example.com의 team/shop에 MR을 만듭니다").waitFor();
    git("remote", "set-url", "origin", "git@code.example.com:team/shop.git");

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

test("what a run may read, where it works and which secret a command gets is said on the pages", async () => {
  const w = await open({
    // A home folder of its own, with settings that have a password in them.
    env: (dir) => {
      mkdirSync(join(dir, "user/.gradle"), { recursive: true });
      writeFileSync(join(dir, "user/.gradle/gradle.properties"), "registryPassword=x\n");
      return { HOME: join(dir, "user") };
    },
  });
  const { page: p, call } = w;
  try {
    const path = join(w.dir, "shop");
    mkdirSync(path);
    writeFileSync(join(path, "build.gradle"), "");
    const git = (...args) =>
      execFileSync("git", ["-C", path, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args]);
    git("init", "-q", "-b", "main");
    git("add", "-A");
    git("commit", "-q", "-m", "first");
    const commands = { test: "true" };
    await call("repositories.save", { id: "shop", repository: { name: "shop", path, base: "main", commands } });
    const shop = async () => (await call("repositories.get", { id: "shop" })).repository;
    await w.go("/repositories/shop");
    // Few need it, so it is folded away and says so. A file is in one place only, however it was opened.
    const files = p.getByText("에이전트에게 더 열어 줄 파일");
    assert.ok(!(await p.getByLabel("~/.gradle/gradle.properties").isVisible()));
    await files.click();
    await p.getByLabel("~/.gradle/gradle.properties").check();
    await p.getByText("1개 열림").waitFor();
    assert.equal(await p.getByLabel("읽기만").inputValue(), "");
    await p.getByLabel("읽기만").fill("~/work/shared");
    await p.getByLabel("읽기만").press("Tab");
    await p.getByText("2개 열림").waitFor();
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-asks.png` });
    await w.button("저장", { exact: true }).click();
    await until(
      "it is saved",
      async () => (await shop()).readable?.join() === "~/.gradle/gradle.properties,~/work/shared",
    );

    await w.go("/settings/general");
    const folder = p.getByLabel("작업 폴더");
    await folder.fill(path);
    await folder.press("Enter");
    await p.getByText("Git 레포지토리 안의 폴더입니다").waitFor();
    assert.equal(await folder.inputValue(), "", "it is shown although it was not taken");
    await folder.fill(join(w.dir, "work"));
    await folder.press("Enter");
    await until("it is taken", async () => (await call("settings.get")).settings.trees === join(w.dir, "work"));

    const text = `version: 1
name: Test
repository: shop
triggers: [{ use: core/manual }]
steps:
  - { id: test, name: 테스트, use: core/command, with: { run: "true" } }
`;
    await call("pipelines.create", { id: "t", template: "blank" });
    await call("pipelines.save", { id: "t", text });
    await w.go("/pipelines/t");
    await p
      .getByRole("button", { name: /테스트/ })
      .first()
      .click();
    const secrets = p.getByRole("textbox", { name: /^비밀값/ });
    await secrets.fill("REGISTRY_PASSWORD=registry\nSCAN=scanner-token");
    await secrets.press("Tab");
    await until("it is in the file", async () =>
      (await call("pipelines.get", { id: "t" })).text.includes(
        "secrets: { REGISTRY_PASSWORD: registry, SCAN: scanner-token }",
      ),
    );
    await p.getByText("아직 저장되지 않음: registry, scanner-token").waitFor();
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-secret.png` });

    // It is said before the start that the value is not there, and no longer once it is.
    await call("pipelines.deploy", { id: "t", agreed: (await call("pipelines.get", { id: "t" })).reach });
    await w.go("/start/t");
    const said = p.getByText("저장되지 않은 비밀값이 있습니다: registry, scanner-token.");
    await said.waitFor();
    if (process.env.SHOT) await p.screenshot({ path: `${process.env.SHOT}-start.png` });
    await w.button("저장하러 가기").click();
    // Nobody has to remember what they are called.
    const name = p.getByLabel("이름", { exact: true }),
      value = p.getByLabel("값", { exact: true });
    for (const [n, left] of [
      ["registry", "scanner-token"],
      ["scanner-token", ""],
    ]) {
      await until("the name is there", async () => (await name.inputValue()) === n);
      assert.equal(await p.getByRole("button", { name: "scanner-token" }).count(), left ? 1 : 0);
      if (process.env.SHOT && left) await p.screenshot({ path: `${process.env.SHOT}-secrets.png` });
      await until("it can be typed", () => value.evaluate((el) => el === document.activeElement));
      await value.fill(`value-of-${n}`);
      await w.button("저장", { exact: true }).click();
      await until("it is saved", async () => (await call("secrets.list")).includes(n));
    }
    await w.go("/start/t");
    await p.getByRole("heading", { name: "이렇게 진행됩니다" }).waitFor();
    await said.waitFor({ state: "detached" });
    // A refusal is said by the browser as well.
    assert.deepEqual(
      w.problems.filter((x) => !x.includes("400")),
      [],
    );
  } finally {
    await w.close();
  }
});
