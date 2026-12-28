// Your own trigger: made, broken, mended, installed and used in a pipeline.
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { open, until } from "./lib.mjs";

test("someone writes a trigger and a pipeline starts from it", async () => {
  const w = await open();
  const { page: p, button: b, call } = w;
  try {
    await w.go("/extensions");
    await b("직접 만들기").click();
    const dialog = p.getByRole("dialog");
    await dialog.getByLabel("이름").fill("deploy-event");
    await dialog.getByRole("button", { name: "만들기" }).click();
    const dir = await dialog.locator("pre").innerText();
    assert.ok(dir.startsWith(w.dir) || dir.startsWith(`/private${w.dir}`), `made in ${dir}`);
    await dialog.getByRole("button", { name: "확장 보기" }).click();
    await p.getByText("모두 통과").waitFor();

    // A mistake shows up on its own after saving, and it cannot be installed like that.
    const main = join(dir, "main.mjs");
    const good = readFileSync(main, "utf8");
    writeFileSync(main, good.replace("emit({", "emitt({"));
    await p.getByText("고칠 것 있음").waitFor();
    assert.ok(await b(/^v.*설치$/).isDisabled());
    writeFileSync(main, good);
    await p.getByText("모두 통과").waitFor();

    await b("시험", { exact: true }).click();
    await p.getByText("1건을 찾았습니다").waitFor();
    await b(/v0.1.0 설치/).click();
    await until("it is installed", async () => {
      const x = (await call("extensions.list")).extensions.find((e) => e.name === "deploy-event");
      return x && !x.dev;
    });

    const yaml = `version: 1
name: Deploys
triggers:
  - use: deploy-event/item@0
    start_from: existing
    inputs: { title: "\${{ event.title }}", request: "\${{ event.text }}" }
steps:
  - { id: ok, name: Look, use: core/approval }
`;
    const { id } = await call("pipelines.create", { id: "deploys", template: "blank" });
    await call("pipelines.save", { id: id ?? "deploys", text: yaml });
    await call("pipelines.deploy", { id: "deploys" });
    const run = await until("the event starts a run", async () => (await call("runs.list", {}))[0]);
    assert.equal(run.title, "Example");
    await w.go("/inbox");
    await p.getByText("Example").first().waitFor();
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
