// From the first start to an approved change, pressing what a person presses.
import assert from "node:assert/strict";
import test from "node:test";
import { open, until } from "./lib.mjs";

test("a person takes the demo from the first start to the end", async () => {
  const w = await open({ setup: false });
  const { page: p, button: b, call } = w;
  try {
    await b("시연 먼저 보기").click();
    await b("결정하기").click();
    await p.getByText("사유를 어디에 저장할까요?").first().waitFor();

    // Nothing can be approved while a choice is open.
    assert.ok(await b(/고를 것 2개 남음/).isDisabled());

    // Talking proposes a change, and only the button makes it.
    await p.getByLabel("에이전트에게 말하기").fill("통계는 이번에 빼 주세요");
    await p.keyboard.press("Enter");
    await b("이대로 고치기").waitFor();
    const before = await call("runs.get", { id: 1 });
    assert.equal(before.artifacts.filter((a) => a.step === "design").length, 1, "talking changed the plan");
    await b("이대로 고치기").click();
    await until("the plan is checked again", async () => {
      const v = await call("runs.get", { id: 1 });
      return v.wait && v.artifacts.filter((a) => a.step === "design").length === 2;
    });

    await p.getByText("취소 이력 테이블 만들기").first().click();
    assert.ok(await b(/고를 것 1개 남음/).isDisabled());
    await p.getByText('"미입력"으로 표시').first().click();
    await b("승인", { exact: true }).click();

    // The code comes back. Files that matter have to be opened first.
    await b(/꼭 볼 파일/).waitFor();
    assert.ok(await b(/꼭 볼 파일/).isDisabled());
    await p.getByRole("tab", { name: /바뀐 코드/ }).click();
    const must = (await call("waits.list"))[0].payload.must_view.map((m) => m.path);
    for (const file of must) await p.getByRole("button", { name: new RegExp(file.replace(/[/.]/g, "\\$&")) }).click();
    await b("승인", { exact: false }).click();
    await until("the run ends", async () => (await call("runs.get", { id: 1 })).run.status === "done");

    const record = await call("record", { run: 1 });
    assert.equal(record.filter((r) => r.what === "approve").length, 2);
    const plan = record.filter((r) => r.what === "approve").at(-1);
    assert.deepEqual(
      plan.detail.choices.map((c) => c.label),
      ["취소 이력 테이블 만들기", '"미입력"으로 표시'],
    );
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("a plan can be sent back and rejected, and the keyboard is enough", async () => {
  const w = await open();
  const { page: p, button: b, call } = w;
  try {
    const { run } = await call("demo");
    await p.reload();
    await until("it waits", async () => (await call("runs.get", { id: run })).wait);
    await w.go("/inbox");
    await p.getByText("주문 취소 사유 입력 추가").first().waitFor();

    // Tab to the item, open it, and tab to a choice.
    const focused = () => p.evaluate(() => document.activeElement?.closest("button")?.textContent ?? "");
    for (let i = 0; i < 30 && !(await focused()).includes("승인, 고를 것"); i++) await p.keyboard.press("Tab");
    await p.keyboard.press("Enter");
    await p.getByText("사유를 어디에 저장할까요?").first().waitFor();

    await b("앞 스텝부터").click();
    const back = p.getByRole("dialog");
    await back.getByLabel(/어느 스텝부터/).selectOption({ label: "영향도 분석" });
    await back.getByRole("button", { name: "다시 실행" }).click();
    await until("the step ran twice", async () => {
      const v = await call("runs.get", { id: run });
      return v.wait && v.steps.filter((s) => s.step === "impact").length === 2;
    });

    await b("반려", { exact: true }).click();
    const no = p.getByRole("dialog");
    await no.getByText("지금 할 일이 아님").click();
    await no.getByRole("button", { name: "반려", exact: true }).click();
    await until("it is rejected", async () => (await call("runs.get", { id: run })).run.status === "rejected");
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
