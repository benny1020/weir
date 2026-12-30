import { useState } from "react";
import { go, useCore } from "../lib/core";
import { modelWord } from "../lib/crew";
import { type Standing, asked, crewOf, stepStatus, waitWord } from "../lib/standing";
import { partsOf } from "../lib/places";
import { Changes } from "../ui/Changes";
import type { AgentRun, Json, RunView, Step, StepRun } from "../lib/types";
import { said } from "../lib/said";
import { ago, clock, count, money, span, t } from "../lib/words";
import { Icon, type IconName } from "../ui/icons";
import { Outcome } from "../ui/Outcome";
import { Button, Loading, Logs, Tabs } from "../ui/parts";
import { Document, Reviews } from "./Review";
import { AsRule } from "./Rule";
import { Face, Talk } from "./Talk";

export type Tab = "talk" | "result" | "checks" | "told" | "log";

const SIGN: Record<Standing, [IconName | "", string]> = {
  done: ["check", "var(--go)"],
  open: ["alert", "var(--human)"],
  running: ["", "var(--agent)"],
  sleeping: ["clock", "var(--agent)"],
  waiting: ["hand", "var(--human)"],
  failed: ["x", "var(--red-ink)"],
  unclear: ["alert", "var(--red-ink)"],
  stopped: ["stop", "var(--ink3)"],
  skipped: ["minus", "var(--faint)"],
  later: ["", "var(--faint)"],
};
const Sign = ({ state }: { state: Standing }) => (
  <span style={{ width: 16, display: "grid", placeItems: "center", color: SIGN[state][1], flex: "none" }}>
    {state === "running" ? (
      <span className="spin" style={{ width: 13, height: 13 }} />
    ) : SIGN[state][0] ? (
      <Icon name={SIGN[state][0] as IconName} size={14} width={2.5} />
    ) : (
      <i className="dot" style={{ width: 6, height: 6 }} />
    )}
  </span>
);

/** What something has cost, in dollars where the tool says so and in tokens where it does not. */
export const paid = (x: { cost_usd: number; tokens: number }) =>
  [
    x.cost_usd > 0 || !x.tokens ? money(x.cost_usd) : "",
    x.tokens ? t(`토큰 ${count(x.tokens)}`, `${count(x.tokens)} tokens`) : "",
  ]
    .filter(Boolean)
    .join(", ");
const waited = (v: RunView) =>
  v.steps
    .filter((s) => v.pipeline.steps.some((x) => x.id === s.step && ["core/approval", "core/ask"].includes(x.use)))
    .reduce((n, s) => n + (Date.parse(s.ended_at ?? "") - Date.parse(s.started_at) || 0), 0) +
  (v.wait ? Date.now() - Date.parse(v.wait.created_at) : 0);

/** Before a step is picked: what the run was for, where it is, and whom to ask. */
export function RunPane({
  v,
  pick,
  onCode,
  link,
}: {
  v: RunView;
  pick: (step: string, agent?: string) => void;
  onCode: () => void;
  /** Its pull request. */
  link?: string;
}) {
  const steps = v.pipeline.steps.map((s) => ({ s, state: stepStatus(v, s) })),
    now = steps.find((x) => x.state === "running")?.s,
    live = now && v.steps.filter((x) => x.step === now.id).pop(),
    request = String(v.run.inputs?.request ?? v.run.title),
    worked = v.agent_runs.length > 0,
    human = v.steps.length ? waited(v) : 0,
    total = (Date.parse(v.run.ended_at ?? "") || Date.now()) - Date.parse(v.run.created_at),
    long = (ms: number) => span(new Date(Date.now() - ms).toISOString());
  return (
    <div
      className="scroll"
      style={{ flex: 1, padding: "16px 18px 22px", display: "flex", flexDirection: "column", gap: 18 }}
    >
      {v.run.status === "done" && <Outcome v={v} onCode={onCode} link={link} />}
      <section className="sect">
        <h3>{t("요청", "Request")}</h3>
        <p style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", maxHeight: 160, overflow: "auto" }}>{request}</p>
      </section>
      {v.run.error && (
        <div className={`note ${v.run.status === "rejected" ? "" : "bad"}`} style={{ whiteSpace: "pre-wrap" }}>
          {v.run.status === "rejected" && t("반려 이유: ", "Rejected: ")}
          {said(v.run.error)}
        </div>
      )}
      {v.wait && (
        <div className="note wait col" style={{ gap: 10 }}>
          <span>
            {t("사람의 결정을 기다립니다: ", "Waits for a person: ")}
            {v.pipeline.steps.find((s) => s.id === v.wait!.step)?.name ?? v.wait.step}
            {v.wait.kind !== "approval" && `. ${waitWord(v.wait)[1]}`}
          </span>
          <div>
            <Button small kind="go" onClick={() => go("inbox", v.wait!.id)}>
              {t("결정하기", "Decide")}
            </Button>
          </div>
        </div>
      )}
      {v.run.status !== "done" && partsOf(v).length > 0 && (
        <section className="sect">
          <h3>{t("PR (병합 순서)", "Pull requests (merge order)")}</h3>
          <Changes v={v} />
        </section>
      )}
      {worked && (
        <div className="note row" style={{ alignItems: "flex-start" }}>
          <Icon name="msg" size={16} />
          <span className="grow">
            {t(
              "지도나 아래 목록에서 에이전트를 누르면 대화합니다. 왜 이렇게 했는지 묻고, 한 일을 고치게 할 수 있습니다.",
              "Press an agent on the map or below to talk with it. Ask why it did something, or have it change its work.",
            )}
          </span>
        </div>
      )}
      <section className="sect">
        <h3>{t("스텝", "Steps")}</h3>
        <div className="steps">
          {steps.map(({ s, state }) => {
            const last = v.steps.filter((x) => x.step === s.id && !x.stale && x.status !== "skipped").pop(),
              crew = crewOf(v, s);
            return (
              <button
                type="button"
                key={s.id}
                onClick={() => pick(s.id)}
                style={{ opacity: state === "later" ? 0.6 : 1 }}
              >
                <Sign state={state} />
                <span className="grow cut">{s.name || s.id}</span>
                {crew.some(asked) && (
                  <span className="row" style={{ gap: 3, color: "var(--ink3)", fontSize: 12.5 }}>
                    <Icon name="msg" size={13} />
                    {crew.reduce((n, c) => n + asked(c), 0)}
                  </span>
                )}
                <span className="row" style={{ gap: 3 }}>
                  {crew.map((c) => (
                    <Face key={c.agent} who={v.agents[c.agent]} size={18} />
                  ))}
                </span>
                <small>
                  {state === "skipped"
                    ? t("건너뜀", "left out")
                    : state === "open"
                      ? t("다시 검사", "again later")
                      : last
                        ? span(last.started_at, last.ended_at)
                        : ""}
                </small>
              </button>
            );
          })}
        </div>
      </section>
      <Reasons v={v} />
      <section className="sect">
        <h3>{t("시간과 비용", "Time and cost")}</h3>
        <dl className="facts-list">
          {[
            [t("사람을 기다린 시간", "Waiting for people"), human ? long(human) : t("없음", "none")],
            [t("일한 시간", "Working"), long(Math.max(0, total - human))],
            [t("실행 비용", "The run"), paid(v.run as { cost_usd: number; tokens: number })],
            ...(v.talk.n ? [[t("대화 비용", "Talking"), paid(v.talk)]] : []),
          ].map(([k, x]) => (
            <div key={k}>
              <dt>{k}</dt>
              <dd>{x}</dd>
            </div>
          ))}
        </dl>
      </section>
      {live && now && (
        <section className="sect">
          <h3>{t(`지금 하는 일: ${now.name || now.id}`, `Going on now: ${now.name || now.id}`)}</h3>
          <div style={{ height: 190, display: "flex" }}>
            <Logs key={live.id} step={live.id} live />
          </div>
        </section>
      )}
    </div>
  );
}

/** One step: the talk with its agent, what it handed in, and how that was checked. */
/** What people said when they sent work back or went on in spite of something. */
function Reasons({ v }: { v: RunView }) {
  const list = v.record
    .map((x) => ({ at: x.at, step: x.detail?.from ?? x.detail?.step, text: x.detail?.note ?? x.detail?.reason }))
    .filter((x) => typeof x.text === "string" && x.text.trim());
  if (!list.length) return null;
  return (
    <section className="sect">
      <h3>{t("사람이 남긴 이유", "Reasons people gave")}</h3>
      {list.map((x, i) => (
        <div key={i} className="row" style={{ alignItems: "flex-start", fontSize: 13.5 }}>
          <span className="grow" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
            {x.text}
            <span className="sub" style={{ display: "block" }}>
              {[v.pipeline.steps.find((s) => s.id === x.step)?.name ?? x.step, ago(x.at)].filter(Boolean).join(", ")}
            </span>
          </span>
          <AsRule text={x.text} run={v} />
        </div>
      ))}
    </section>
  );
}

export function StepPane({
  v,
  step,
  agent,
  chosen,
  setTab,
  wide,
  setWide,
  onCode,
  again,
}: {
  v: RunView;
  step: Step;
  agent?: string;
  chosen: Tab | "";
  setTab: (tab: Tab) => void;
  wide: boolean;
  setWide: (wide: boolean) => void;
  onCode: () => void;
  again: () => void;
}) {
  const status = stepStatus(v, step);
  const tries = v.steps.filter((s) => s.step === step.id && s.status !== "skipped"),
    [pick, setPick] = useState(-1),
    cur: StepRun | undefined = tries[pick < 0 ? tries.length - 1 : pick];
  const agents = v.agent_runs.filter((a) => a.step_run_id === cur?.id),
    arts = v.artifacts.filter((a) => a.step === step.id),
    art = arts[arts.length - 1];
  const checks = agents.flatMap((a) => (a.rounds ?? []).map((r) => ({ a, r }))),
    working = cur?.status === "running";
  const names = { approval: v.record.filter((x) => x.detail?.step === step.id) };
  const crew = crewOf(v, step);
  // Pressing the first name in a step means the first agent.
  agent = (crew.find((c) => c.agent === agent) ?? crew[0])?.agent;
  const back = Math.max(0, ...v.steps.filter((s) => s.step === step.id && s.stale).map((s) => Date.parse(s.ended_at!)));
  const opts: [Tab, string][] = [
    ...(agent ? [["talk", t("대화", "Talk")] as [Tab, string]] : []),
    ["result", t("결과", "Result")],
    ...(checks.length ? [["checks", t("하네스", "Harness")] as [Tab, string]] : []),
    ...(agents.length ? [["told", t("전달된 내용", "Input")] as [Tab, string]] : []),
    ...(cur ? [["log", t("로그", "Log")] as [Tab, string]] : []),
  ];
  const tab = opts.find((o) => o[0] === chosen)?.[0] ?? (agent ? "talk" : "result");
  return (
    <>
      <div className="pane-top">
        <div className="row">
          <h2>
            {step.name || step.id}
            {crew.length === 1 && (
              <span className="with">
                <Face who={v.agents[agent!]} size={18} />
                {v.agents[agent!]?.name ?? agent}
              </span>
            )}
          </h2>
          <div className="row">
            {cur && step.use !== "core/approval" && !["later", "running", "sleeping", "waiting"].includes(status) && (
              <Button small icon="undo" onClick={again}>
                {t("여기로 돌아가기", "Go back here")}
              </Button>
            )}
            {tab === "talk" && (
              <Button
                small
                kind="ghost"
                icon={wide ? "right" : "fit"}
                name={wide ? t("지도와 함께 보기", "Beside the map") : t("대화 넓게 보기", "Talk on the whole page")}
                onClick={() => setWide(!wide)}
              />
            )}
            <Button
              small
              kind="ghost"
              icon="x"
              name={t("닫고 실행 요약 보기 (Esc)", "Close and see the run (Esc)")}
              onClick={() => go("runs", v.run.id)}
            />
          </div>
        </div>
        {tab !== "talk" && tries.length > 1 && (
          <div className="row wrap" style={{ gap: 5 }}>
            <span className="sub">{t("시도", "Tries")}</span>
            {tries.map((s, i) => (
              <button
                type="button"
                key={s.id}
                className={`chip ${s.status === "done" ? "ok" : s.status === "failed" ? "bad" : ""}`}
                style={{ outline: cur === s ? "2px solid var(--blue-line)" : undefined }}
                onClick={() => setPick(i)}
              >
                {i + 1}
                {s.stale ? t(" 지난 것", " old") : ""}
              </button>
            ))}
          </div>
        )}
        {tab !== "talk" && cur && (
          <div className="sub">
            {clock(cur.started_at)}, {span(cur.started_at, cur.ended_at)}
            {cur.tokens ? t(`, 토큰 ${count(cur.tokens)}`, `, ${count(cur.tokens)} tokens`) : ""}
            {cur.cost_usd ? `, ${money(cur.cost_usd)}` : ""}
          </div>
        )}
        <Tabs value={tab} options={opts} onChange={setTab} />
        {tab === "talk" && crew.length > 1 && (
          <div className="row wrap" style={{ gap: 6 }} role="group" aria-label={t("에이전트", "Agent")}>
            {crew.map((c) => (
              <button
                type="button"
                key={c.agent}
                className="idea who"
                aria-pressed={c.agent === agent}
                onClick={() => go("runs", v.run.id, step.id, c.agent)}
              >
                <Face who={v.agents[c.agent]} size={18} />
                {v.agents[c.agent]?.name ?? c.agent}
              </button>
            ))}
          </div>
        )}
      </div>
      {tab === "talk" && (
        <Talk key={agent} view={v} step={step.id} agent={agent!} place="run" wide={wide} onCode={onCode} />
      )}
      <div
        hidden={tab === "talk"}
        className={tab === "log" ? "" : "scroll"}
        style={{
          flex: 1,
          minHeight: 0,
          padding: "4px 18px 18px",
          display: tab === "talk" ? "none" : "flex",
          flexDirection: "column",
          gap: 16,
        }}
      >
        {status === "waiting" && v.wait && (
          <div className="note wait col" style={{ gap: 10 }}>
            <span>{t("여기서 멈추고 결정을 기다립니다.", "It stopped here and waits for a decision.")}</span>
            <div>
              <Button small kind="go" onClick={() => go("inbox", v.wait!.id)}>
                {t("결정하기", "Decide")}
              </Button>
            </div>
          </div>
        )}
        {!cur && status !== "waiting" && (
          <p className="sub">
            {status === "skipped"
              ? t(
                  "작은 변경이거나 조건에 맞지 않아 건너뛰었습니다. Weir가 판단했고, 에이전트가 정한 것이 아닙니다.",
                  "Left out because the change is small or the condition did not hold. Weir decided that, not an agent.",
                )
              : status === "stopped"
                ? t("이 스텝에서 멈췄습니다.", "The run stopped at this step.")
                : t("아직 시작하지 않았습니다.", "Not started yet.")}
          </p>
        )}
        {tab === "result" && (
          <>
            {names.approval.map((x, i) => (
              <div
                key={i}
                className="card"
                style={{ padding: "12px 14px", opacity: Date.parse(x.at) <= back ? 0.55 : undefined }}
              >
                <b style={{ fontWeight: 600 }}>{x.who === "weir" ? "Weir" : x.who}</b>{" "}
                <span className="sub">
                  {recordWord(x.what)}, {clock(x.at)}
                  {Date.parse(x.at) <= back && t(", 지난 것", ", no longer counts")}
                </span>
                {x.detail.choices?.map((c: Json, j: number) => (
                  <div key={j} style={{ marginTop: 6 }}>
                    <span className="sub">{c.question}</span>
                    <div>{c.label}</div>
                  </div>
                ))}
                {x.detail.reason && <div style={{ marginTop: 6 }}>{x.detail.reason}</div>}
                {x.detail.sha && (
                  <div className="sub mono" style={{ marginTop: 6 }}>
                    {x.detail.sha.slice(0, 10)}
                  </div>
                )}
              </div>
            ))}
            {cur?.error && (
              <div className="note bad" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
                {said(cur.error)}
              </div>
            )}
            {cur?.status === "sleeping" && (
              <div className="note">
                {said(cur.output?.reason ?? "") || t("정한 시간까지 기다립니다", "Waiting for the set time")}
                {cur.wake_at && `, ${clock(cur.wake_at)}`}
              </div>
            )}
            {agents.map((a) => (
              <AgentLine key={a.id} a={a} v={v} />
            ))}
            {art && cur && !cur.stale ? (
              <>
                <Document a={art.data} />
                {(art.data.reviews ?? [art.data]).some((r: Json) => r.findings?.length) && (
                  <Reviews a={art.data} name={step.name || step.id} run={v} />
                )}
              </>
            ) : (
              !agents.length &&
              !names.approval.length &&
              cur?.output &&
              !cur.error && (
                <pre
                  className="mono"
                  style={{ margin: 0, whiteSpace: "pre-wrap", overflowWrap: "anywhere", fontSize: 12.5 }}
                >
                  {cur.output.text ?? JSON.stringify(cur.output, null, 2)}
                </pre>
              )
            )}
          </>
        )}
        {tab === "checks" &&
          checks.map(({ a, r }) => (
            <section key={`${a.id}-${r.round}`} className="sect">
              <h3>
                {v.agents[a.agent]?.name ?? a.agent}{" "}
                <span className="sub">{t(`${r.round}번째 확인`, `Check ${r.round}`)}</span>
              </h3>
              <div className="card">
                {r.checks.map((c, i) => (
                  <details
                    key={i}
                    style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}
                    open={!c.ok}
                  >
                    <summary className="row" style={{ cursor: c.detail ? "pointer" : "default", listStyle: "none" }}>
                      <span style={{ color: c.ok ? "var(--green-ink)" : "var(--red-ink)", display: "flex" }}>
                        <Icon name={c.ok ? "check" : "x"} size={15} width={2.25} />
                      </span>
                      <span className="grow">{c.name}</span>
                      {c.run && (
                        <span className="sub mono cut" style={{ maxWidth: 150 }}>
                          {c.run}
                        </span>
                      )}
                    </summary>
                    {c.detail && (
                      <pre
                        className="mono"
                        style={{
                          margin: "8px 0 0",
                          whiteSpace: "pre-wrap",
                          overflowWrap: "anywhere",
                          fontSize: 12,
                          color: "var(--ink2)",
                        }}
                      >
                        {c.detail.replace(/^```\w*$/gm, "").trim()}
                      </pre>
                    )}
                  </details>
                ))}
              </div>
            </section>
          ))}
        {tab === "checks" && (
          <p className="sub">
            {t(
              "Weir가 직접 돌린 결과입니다. 에이전트가 쓴 말이 아닙니다.",
              "Weir ran these itself. They are not the agent's word.",
            )}
          </p>
        )}
        {tab === "told" && agents.map((a) => <Told key={a.id} id={a.id} name={v.agents[a.agent]?.name ?? a.agent} />)}
        {tab === "log" && (cur ? <Logs key={cur.id} step={cur.id} live={working} /> : null)}
      </div>
    </>
  );
}

export const recordWord = (w: string) =>
  (
    ({
      approve: t("승인", "approved"),
      reject: t("반려", "rejected"),
      answer: t("답함", "answered"),
      start: t("시작", "started"),
      stop: t("중단", "stopped"),
      deploy: t("배포", "deployed"),
      "overruled the review": t("리뷰를 넘김", "overruled the review"),
      "no approval needed": t("승인이 필요 없다고 판단", "decided that no approval is needed"),
      "try again": t("다시 하게 함", "tried again"),
      "changed the document": t("채팅으로 문서를 고침", "changed the document by chat"),
      "asked for a change": t("채팅으로 수정을 맡김", "asked for a change by chat"),
      "run again": t("앞 스텝부터 다시 실행", "ran it again from a step"),
      "start over": t("처음부터 다시 실행", "started over"),
      "took the approval back": t("승인을 취소함", "took the approval back"),
      skipped: t("건너뜀", "went on without it"),
      confirmed: t("끝났다고 확인", "confirmed that it went through"),
      "full path": t("변경이 커져 건너뛴 스텝을 실행", "ran the skipped steps because the change grew"),
    }) as Record<string, string>
  )[w] ?? w;

const AgentLine = ({ a, v }: { a: AgentRun; v: RunView }) => {
  const x = v.agents[a.agent];
  return (
    <div className="row">
      <Face who={x} />
      <span className="grow">
        <b className="cut" style={{ display: "block", fontWeight: 600, fontSize: 13.5 }}>
          {x?.name ?? a.agent}
        </b>
        <span className="sub">
          {[
            modelWord(a.model),
            x?.runner === "demo" && t("시연", "demo"),
            a.rounds &&
              a.rounds.length > 1 &&
              t(`하네스에서 ${a.rounds.length - 1}번 고침`, `sent back ${a.rounds.length - 1}× by its harness`),
          ]
            .filter(Boolean)
            .join(", ")}
        </span>
      </span>
      {a.status === "running" ? (
        <span className="spin" style={{ color: "var(--blue-ink)" }} />
      ) : (
        <span className={`dot ${a.status === "done" ? "ok" : a.status === "failed" ? "bad" : ""}`} />
      )}
    </div>
  );
};
function Told({ id, name }: { id: number; name: string }) {
  const { data } = useCore<Json>("agent_runs.get", { id });
  if (!data) return <Loading />;
  return (
    <section className="sect">
      <h3>{name}</h3>
      {[
        [t("일반 지침", "Standing instructions"), data.system],
        [t("이번 업무", "This task"), data.prompt],
      ].map(([k, x]) => (
        <details key={k} className="card" style={{ padding: "9px 13px" }}>
          <summary style={{ cursor: "pointer", fontWeight: 500 }}>
            {k}{" "}
            <span className="sub">
              {t(
                `약 ${count(Math.round((x ?? "").length / 2))} 토큰`,
                `about ${count(Math.round((x ?? "").length / 4))} tokens`,
              )}
            </span>
          </summary>
          <pre
            className="mono"
            style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", fontSize: 12, margin: "8px 0 0" }}
          >
            {x}
          </pre>
        </details>
      ))}
    </section>
  );
}
