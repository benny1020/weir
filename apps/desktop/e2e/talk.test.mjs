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
    const cost = (await call("runs.get", { id })).run.cost_usd;
    await w.go("#/history/demo");
    await p.getByRole("heading", { name: "개발 (시연) 이력" }).waitFor();
    assert.match(await p.locator(".facts").innerText(), /끝까지 간 비율\s*100%/);
    // From the list to the map, and from the agent on the map to its conversation.
    await p.getByText("주문 취소 사유 입력 추가").click();
    await p.getByText("9개 중 9개 완료").waitFor();
    await p.getByText("에이전트를 누르면 대화합니다").waitFor();
    await p.getByRole("button", { name: "설계자와 대화" }).click();
    await p.getByRole("region", { name: "설계자와 대화" }).waitFor();
    // What it would change in a document is shown as it is, in the language of the window.
    await p.getByRole("button", { name: "다른 방법은 없었나요?" }).click();
    await p.getByText("+ 관리자 통계는 다음 작업으로 남깁니다.").waitFor();
    assert.equal(await p.getByText(/Change "/).count(), 0);
    // An approval cannot be gone back to on its own.
    await p.getByRole("button", { name: /최종 승인, 사람/ }).click();
    await p.getByRole("complementary", { name: "최종 승인" }).waitFor();
    assert.equal(await p.getByRole("button", { name: "여기로 돌아가기" }).count(), 0);
    await p.getByRole("button", { name: "개발자와 대화" }).click();
    const talk = p.getByRole("region", { name: "개발자와 대화" });
    // The map stays, and is large enough to read and to press.
    const row = await p.getByRole("button", { name: "개발자와 대화" }).boundingBox();
    assert.ok(row.height >= 24, `an agent on the map is only ${row.height}px high`);
    await talk.getByText("사유를 고르지 않으면 취소할 수 없고").waitFor();
    await p.getByRole("button", { name: "무엇을 왜 바꿨나요?" }).click();
    await talk.getByText("고객센터가 모아서 볼 수 있고").waitFor();
    await p.getByRole("button", { name: "도구를 2번 쓰고 답함" }).click();
    await talk.getByText("Read test/order.test.js").waitFor();

    // On the whole page it is the same talk, with what is being typed.
    await p.getByLabel("에이전트에게 말하기").fill("쓰던 말");
    await p.getByRole("button", { name: "대화 넓게 보기" }).click();
    assert.equal(await p.locator(".map").isVisible(), false);
    assert.equal(await p.getByLabel("에이전트에게 말하기").inputValue(), "쓰던 말");
    // The first Esc leaves the message, the second one the wide page.
    await p.getByLabel("에이전트에게 말하기").click();
    await p.keyboard.press("Escape");
    assert.equal(await p.locator(".map").isVisible(), false);
    await p.keyboard.press("Escape");
    await p.locator(".map").waitFor();
    await talk.getByText("고객센터가 모아서 볼 수 있고").waitFor();

    // Half a Korean syllable is finished with Enter as well, and that must not send anything.
    const box = p.getByLabel("에이전트에게 말하기");
    await box.fill("고객센터에서 사유로 주문을 찾을 수 있나요?");
    await box.dispatchEvent("keydown", { key: "Enter", isComposing: true, bubbles: true });
    assert.equal(await talk.locator(".me").count(), 1);
    await box.press("Enter");
    const offer = p.getByRole("group", { name: "제안하는 변경" });
    await offer.getByText("취소 사유로 주문을 골라 볼 수 있게 합니다").waitFor();
    assert.equal(await box.inputValue(), "");
    const { run, talk: paid } = await call("runs.get", { id });
    assert.equal(run.status, "done", "talking changed the run");
    assert.ok(paid.cost_usd > 0 && Math.abs(run.cost_usd - cost) < 1e-9, "talking changed what the run has cost");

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
    assert.equal(v.messages.find((m) => m.proposal?.task).status, "applied");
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
    await w.go(`#/runs/${id}/requirements/demo-requirements@1`);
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
    await p.getByRole("button", { name: "코드 조사관과 대화" }).click();
    await p.getByRole("region", { name: "코드 조사관과 대화" }).waitFor();
    assert.equal(await p.locator(".talk .me").count(), 0);
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("the map says where a run was stopped, paused or rejected", async () => {
  const w = await open({ fast: false });
  try {
    const { page: p, call } = w;
    const get = (id) => call("runs.get", { id });
    const at = (id, step) =>
      until(step, async () => (await get(id)).steps.some((s) => s.step === step && s.status === "running"));
    const { run: a } = await call("demo");
    await at(a, "requirements");
    await call("runs.pause", { id: a });
    await w.go(`#/runs/${a}`);
    await p.getByText("멈춘 곳: 요구사항 분석, 일시 정지").waitFor();
    await p.getByRole("button", { name: /요구사항 분석, 에이전트, 여기서 멈춤/ }).waitFor();
    await call("runs.stop", { id: a });
    await p.getByText("멈춘 곳: 요구사항 분석, 중단").waitFor();
    // Somebody who has not worked yet says so, instead of a box that does nothing.
    await p.getByRole("button", { name: "개발자와 대화" }).click();
    await p.getByText("이 실행에서 아직 일하지 않았습니다.").waitFor();
    assert.ok(await p.getByLabel("에이전트에게 말하기").isDisabled());

    const { run: b } = await call("demo");
    const wait = await until("an approval", async () => (await get(b)).wait);
    await call("waits.decide", { id: wait.id, decision: { action: "reject", reason: "지금 할 일이 아님" } });
    await w.go("#/history/demo");
    await p.getByRole("searchbox").fill("취소 사유");
    await p.getByRole("button", { name: "끝나지 못함" }).click();
    await p.getByText("#2").click();
    await p.getByText("9개 중 4개 완료").waitFor();
    await p.getByText("멈춘 곳: 계획 승인, 반려").waitFor();
    // Back to the history of the pipeline, as it was left.
    await p.getByRole("button", { name: "이력으로" }).click();
    assert.equal(await p.getByRole("searchbox").inputValue(), "취소 사유");
    assert.equal(await p.getByRole("button", { name: "끝나지 못함" }).getAttribute("aria-pressed"), "true");
    // The same place after the window was opened again.
    await w.go(`#/runs/${b}/design/demo-architect@1`);
    await p.reload();
    await p.getByRole("region", { name: "설계자와 대화" }).waitFor();
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});

test("the example of the Anthropic process can be played and talked about", async () => {
  const w = await open();
  try {
    const { page: p, call } = w;
    await w.go("#/inbox");
    await w.button("Anthropic 방식 시연").click();
    const get = () => call("runs.get", { id: 1 });
    const plan = await until("the plan", async () => (await get()).wait);
    await call("waits.decide", { id: plan.id, decision: { action: "approve", choices: { "plan/0": "no" } } });
    const last = await until("the end", async () => {
      const { wait } = await get();
      return wait?.step === "approval" && wait;
    });
    await p.getByText("지금: 위험도별 승인, 사람을 기다림").waitFor();
    const viewed = last.payload.must_view.map((m) => m.path);
    await call("waits.decide", { id: last.id, decision: { action: "approve", viewed } });
    await p.getByText("14개 중 11개 완료, 3개 건너뜀").waitFor();
    // Built twice, because one finding was shown to be true.
    assert.equal(await p.locator(".tries").first().innerText(), "2번째");
    // It is a long one: the map is at its end, and says how much is above.
    const above = p.getByRole("button", { name: /^위에 스텝 \d+개$/ });
    await above.click();
    await p.waitForTimeout(400);
    await p.getByRole("button", { name: "개발자와 대화" }).click();
    await p.getByRole("button", { name: "무엇을 왜 바꿨나요?" }).click();
    await p.getByText("지적 검증에서 사실로 확인돼").waitFor();
    assert.deepEqual(w.problems, []);
  } finally {
    await w.close();
  }
});
