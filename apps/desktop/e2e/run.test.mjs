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

    // The button leads to what is missing, and says so when a box is still empty.
    await p.getByText("다르게 하기").first().click();
    await p.getByText("어떻게 할지 적어야 승인할 수 있습니다").waitFor();
    await b(/고를 것 2개 남음/).click({ force: true });
    await until("the empty box is ready to be written in", () =>
      p.evaluate(() => document.activeElement?.getAttribute("placeholder") === "어떻게 할지 적어 주세요"),
    );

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

    // The end says what came out, and where to go on.
    const outcome = p.getByRole("region", { name: "결과" });
    await outcome.getByText(/파일 \d개를 바꿨습니다/).waitFor();
    await outcome.getByText(/^weir\/1-/).waitFor();
    await outcome.getByRole("button", { name: "내 레포지토리로 시작하기" }).waitFor();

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

    await b("앞 스텝으로").click();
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

test("in the smallest window every dialog can be finished", async () => {
  const w = await open({ width: 860, height: 560, fast: true });
  const { page: p, call } = w;
  try {
    const { run } = await call("demo");
    const { id } = await until("it waits", async () => (await call("runs.get", { id: run })).wait);
    const seen = async (name) => {
      const box = await p.getByRole("dialog").getByRole("button", { name }).boundingBox();
      assert.ok(box.y >= 0 && box.y + box.height <= 560, `${name} is out of sight`);
      await p.keyboard.press("Escape");
    };
    await w.go(`/inbox/${id}`);
    await w.button("앞 스텝으로").click();
    await seen("다시 실행");
    await w.go("/settings/models");
    await w.button("API 키 추가").first().click();
    await seen("저장하고 이걸로 일하기");
    await w.go("/agents");
    await w.button("새 에이전트").click();
    await seen("만들기");
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("a run is not stopped by one press, and can go on afterwards", async () => {
  const w = await open({ fast: true });
  const { page: p, call } = w;
  try {
    const { run } = await call("demo");
    const get = () => call("runs.get", { id: run });
    await until("it waits", async () => (await get()).wait);
    await w.go(`/runs/${run}`);
    const dialog = p.getByRole("dialog");
    await w.button("중단").click();
    await dialog.getByRole("button", { name: "그만두기" }).click();
    assert.equal((await get()).run.status, "waiting");
    await w.button("중단").click();
    await dialog.getByRole("button", { name: "실행 중단" }).click();
    await until("it is stopped", async () => (await get()).run.status === "stopped");
    await w.button("앞 스텝에서 이어 가기").click();
    await dialog.getByRole("button", { name: "다시 실행" }).click();
    await until("it waits again", async () => (await get()).wait);
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
