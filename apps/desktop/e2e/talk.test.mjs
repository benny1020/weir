import assert from "node:assert/strict";
import { test } from "node:test";
import { open, until } from "./lib.mjs";

/** Takes the demo to its end without the window. */
async function finished(call) {
  const { run: id } = await call("demo");
  const at = (step) =>
    until(step, async () => {
      const v = await call("runs.get", { id });
      return v.wait?.step === step && v.wait;
    });
  const choices = { "design/0": "history", "design/1": "none" };
  await call("waits.decide", { id: (await at("plan-approval")).id, decision: { action: "approve", choices } });
  const last = await at("final-approval");
  const viewed = last.payload.must_view.map((m) => m.path);
  await call("waits.decide", { id: last.id, decision: { action: "approve", viewed } });
  await until("done", async () => (await call("runs.get", { id })).run.status === "done");
  return id;
}

test("someone asks an agent about a run that ended long ago", async () => {
  const w = await open();
  try {
    const { page: p, call } = w;
    const id = await finished(call);
    await w.go("#/history/demo");
    await p.getByRole("heading", { name: "개발 (시연) 이력" }).waitFor();
    assert.match(await p.locator(".facts").innerText(), /끝까지 간 비율\s*100%/);
    // From the list to the map, and from the agent on the map to its conversation.
    await p.getByText("주문 취소 사유 입력 추가").click();
    await p.getByText("9개 중 9개 완료").waitFor();
    await p.getByRole("button", { name: "설계자와 대화" }).click();
    await p.getByRole("region", { name: "설계자와 대화" }).waitFor();
    await p.getByRole("button", { name: "개발자와 대화" }).click();
    const talk = p.getByRole("region", { name: "개발자와 대화" });
    await talk.getByText("사유를 고르지 않으면 취소할 수 없고").waitFor();
    await p.getByRole("button", { name: "무엇을 왜 바꿨나요?" }).click();
    await talk.getByText("고객센터가 모아서 볼 수 있고").waitFor();
    await p.getByRole("button", { name: "2번 찾아보고 답함" }).click();
    await talk.getByText("Read test/order.test.js").waitFor();

    // Half a Korean syllable is finished with Enter as well, and that must not send anything.
    const box = p.getByLabel("에이전트에게 말하기");
    await box.fill("고객센터에서 사유로 주문을 찾을 수 있나요?");
    await box.dispatchEvent("keydown", { key: "Enter", isComposing: true, bubbles: true });
    assert.equal(await talk.locator(".me").count(), 1);
    await box.press("Enter");
    const offer = p.getByRole("group", { name: "제안하는 변경" });
    await offer.getByText("취소 사유로 주문을 골라 볼 수 있게 합니다").waitFor();
    assert.equal(await box.inputValue(), "");
    assert.equal((await call("runs.get", { id })).run.status, "done", "talking changed the run");

    // As new work, with everything that is needed to understand it.
    await offer.getByRole("button", { name: "새 업무로 시작" }).click();
    const wish = p.getByLabel("무엇이 바뀌면 좋겠나요?");
    assert.match(await wish.inputValue(), /골라 볼 수 있게[\s\S]*실행 1/);
    await p.goBack();

    // Or as a change to the same run, although it has ended: the agent goes on where it was.
    await offer.getByRole("button", { name: "이 스텝에서 고치기" }).click();
    const dialog = p.getByRole("dialog");
    assert.match(await dialog.getByLabel("이번에는 무엇을 다르게 할까요?").inputValue(), /골라 볼 수 있게/);
    assert.ok(await dialog.getByRole("radio", { name: /지금까지 한 일 위에서 고치기/ }).isChecked());
    await dialog.getByRole("button", { name: "다시 실행", exact: true }).click();
    await until("the approval", async () => (await call("runs.get", { id })).wait?.step === "final-approval");
    const v = await call("runs.get", { id });
    assert.equal(v.messages.find((m) => m.proposal).status, "applied");
    assert.equal(v.agent_runs.filter((a) => a.step === "build").length, 2);
    // The map shows what is done again and what still counts.
    await p.getByText("9개 중 8개 완료").waitFor();
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("an answer can be watched, stopped and asked for again", async () => {
  const w = await open({ fast: false });
  try {
    const { page: p, call } = w;
    const { run: id } = await call("demo");
    await until("the first result", async () =>
      (await call("runs.get", { id })).steps.some((s) => s.step === "impact"),
    );
    await w.go(`#/talk/${id}/requirements/demo-requirements@1`);
    const box = p.getByLabel("에이전트에게 말하기");
    await box.fill("무엇을 근거로 정했나요?");
    await box.press("Enter");
    const talk = p.getByRole("region", { name: "요구사항 분석가와 대화" });
    // While the words come in, a second look at the same conversation shows them too.
    await talk.getByText("저는 시연용").waitFor();
    await p.getByRole("button", { name: "답 멈추기" }).click();
    await talk.getByText("여기서 멈췄습니다").waitFor();
    assert.match(await talk.locator(".you .md").innerText(), /^저는 시연용/);
    await talk.getByRole("button", { name: "다시 묻기" }).click();
    await talk.getByText("이어서 답합니다").waitFor();
    // Another agent has a conversation of its own.
    const other = p.getByRole("navigation", { name: "이 실행에서 일한 에이전트" });
    await other.getByRole("button", { name: /코드 조사관/ }).click();
    await p.getByRole("region", { name: "코드 조사관과 대화" }).waitFor();
    assert.equal(await p.locator(".talk .me").count(), 0);
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
