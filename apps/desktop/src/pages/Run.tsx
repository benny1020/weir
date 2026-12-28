import { useMemo, useState } from "react";
import { call, go, refresh, useAction, useCore, useTick } from "../lib/core";
import { modelWord } from "../lib/crew";
import type { Crew } from "../lib/map";
import type { Mark } from "../ui/Map";
import type { AgentRun, Json, RunView, Step, StepRun } from "../lib/types";
import { clock, count, money, span, statusKind, statusWord, t } from "../lib/words";
import { Icon } from "../ui/icons";
import { PipelineMap } from "../ui/Map";
import { Button, Empty, Loading, Logs, Problem, Seg, Tabs, providerOf } from "../ui/parts";
import { Again, CodeView, Document } from "./Review";
import { Face, Talk } from "./Talk";

/** done, running, sleeping, waiting, failed, unclear, skipped or later. */
export function stepStatus(v: RunView, s: Step): string {
  if (v.wait?.step === s.id)
    return v.wait.kind === "failed" ? "failed" : v.wait.kind === "unclear" ? "unclear" : "waiting";
  if (v.late.includes(s.id)) return "later";
  const mine = v.steps.filter((x) => x.step === s.id && !x.stale),
    last = mine[mine.length - 1];
  if (!last) return "later";
  return ["cancelled", "interrupted", "asked"].includes(last.status)
    ? v.run.status === "running"
      ? "running"
      : "later"
    : last.status;
}

/** What the map needs to show a run. Nothing changes here while only the clock moves. */
export function useRunMap(v?: RunView) {
  const plan = JSON.stringify([v?.pipeline.steps, v?.agents, v?.run.source]);
  const fixed = useMemo(() => {
    const [steps, agents, source]: [Step[] | null, RunView["agents"] | null, string | null] = JSON.parse(plan);
    const crew = (use: string): Crew => {
      const a = agents?.[use];
      return { name: a?.name ?? use, model: modelWord(a?.model), provider: providerOf(a?.runner ?? "", a?.model) };
    };
    return { steps: steps ?? [], crew, triggers: [{ use: source && source !== "manual" ? source : "core/manual" }] };
  }, [plan]);
  const status = useMemo(
    () => (v ? Object.fromEntries(v.pipeline.steps.map((s) => [s.id, stepStatus(v, s)])) : {}),
    [v],
  );
  const marks = useMemo(() => (v ? marksOf(v) : {}), [v]);
  return { ...fixed, status, marks };
}

/** How long each step took, how each agent fares and how often people asked it something. */
function marksOf(v: RunView): Record<string, Mark> {
  const out: Record<string, Mark> = {};
  for (const s of v.pipeline.steps) {
    const last = v.steps.filter((x) => x.step === s.id && !x.stale).pop();
    out[s.id] = { took: last?.ended_at ? span(last.started_at, last.ended_at) : undefined, crew: {} };
    for (const c of crewOf(v, s))
      out[s.id].crew[c.agent] = { state: c.last.status, said: c.said.filter((m) => m.role === "person").length };
  }
  return out;
}

type Tab = "talk" | "result" | "checks" | "told" | "log";

/** `talk` names the agent of the step whose conversation is open. */
export function RunPage({ id, step, agent, talk }: { id: number; step?: string; agent?: string; talk?: string }) {
  const { data: v, error } = useCore<RunView>("runs.get", { id }),
    [look, setLook] = useState<"map" | "time" | "code">("map"),
    mode = talk === undefined ? look : "talk",
    [tab, setTab] = useState<Tab | "">(""),
    [again, setAgain] = useState(""),
    [busy, run] = useAction();
  const live = !!v && ["running", "queued", "sleeping", "waiting"].includes(v.run.status);
  useTick(1000, live);
  const { status, crew, steps, triggers, marks } = useRunMap(v);
  if (error && !v)
    return (
      <div className="sheet">
        <Problem text={error} />
      </div>
    );
  if (!v)
    return (
      <div className="sheet">
        <Loading />
      </div>
    );
  const r = v.run,
    now =
      step ??
      v.wait?.step ??
      steps.find((s) => ["running", "sleeping", "failed"].includes(status[s.id]))?.id ??
      // Nothing goes on here any more, so what is left to do is to look back and ask.
      likely(v)?.step.id ??
      steps[0]?.id;
  const act = (m: string, more: Json = {}) =>
    run(async () => {
      await call(m, { id, ...more });
      refresh("runs.", "waits.", "overview");
    });
  const pr = v.steps.map((s) => s.output?.url).find((u) => typeof u === "string" && u.startsWith("https://"));
  const ended = ["done", "failed", "rejected", "stopped"].includes(r.status);
  const human = v.steps.length ? waited(v) : 0,
    total = (Date.parse(r.ended_at ?? "") || Date.now()) - Date.parse(r.created_at);
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <Button kind="ghost" icon="undo" name={t("실행 목록으로", "Back to runs")} onClick={() => go("runs")} />
        <div className="grow" style={{ minWidth: 200 }}>
          <div className="row">
            <h1 className="cut">{r.title}</h1>
            <span className={`chip ${statusKind(r.status)}`}>
              {r.status === "running" && <span className="spin" style={{ width: 10, height: 10 }} />}
              {statusWord(r.status)}
            </span>
            {!!r.test && <span className="chip">{t("시험 실행", "Test run")}</span>}
          </div>
          <div className="sub cut">
            {v.repository && `${v.repository.name}, `}
            <a
              href={`#/history/${encodeURIComponent(v.pipeline.id)}`}
              title={t("이 파이프라인의 이력", "The history of this pipeline")}
            >
              {v.pipeline.name}
              {r.number ? ` v${r.number}` : ""}
            </a>
            {r.branch && `, ${r.branch}`}
          </div>
        </div>
        <Seg
          label={t("보기", "View")}
          value={mode as string}
          onChange={(m) => {
            if (m === "talk") return openTalk(v, step);
            setLook(m as "map");
            if (talk !== undefined) go("runs", id, ...(step ? [step] : []));
          }}
          options={[
            ["map", t("지도", "Map")],
            ["time", t("시간", "Time")],
            ...(v.repository ? [["code", t("코드", "Code")] as [string, string]] : []),
            ...(v.agent_runs.length ? [["talk", t("대화", "Talk")] as [string, string]] : []),
          ]}
        />
        {pr && (
          <Button icon="ext" onClick={async () => (await import("../lib/core")).openUrl(pr)}>
            PR
          </Button>
        )}
        {r.status === "running" && (
          <Button icon="pause" busy={busy} onClick={() => act("runs.pause")}>
            {t("일시 정지", "Pause")}
          </Button>
        )}
        {r.status === "paused" && (
          <Button kind="pri" icon="play" busy={busy} onClick={() => act("runs.resume")}>
            {t("이어 가기", "Resume")}
          </Button>
        )}
        {!ended && (
          <Button kind="ghost" className="bad" busy={busy} onClick={() => act("runs.stop")}>
            {t("중단", "Stop")}
          </Button>
        )}
        {v.wait && (
          <Button kind="go" icon="hand" onClick={() => go("inbox", v.wait!.id)}>
            {t("결정하기", "Decide")}
          </Button>
        )}
      </div>
      <div
        className="row"
        style={{ padding: "10px 18px", gap: "8px 30px", borderBottom: "1px solid var(--line)", flexWrap: "wrap" }}
      >
        <Progress steps={steps} status={status} />
        {[
          [t("지금까지", "So far"), span(r.created_at, r.ended_at)],
          [
            t("사람을 기다린 시간", "Waiting for people"),
            human ? span(new Date(Date.now() - human).toISOString()) : t("없음", "none"),
          ],
          [t("일한 시간", "Working"), span(new Date(Date.now() - Math.max(0, total - human)).toISOString())],
          [
            t("비용", "Cost"),
            [
              r.cost_usd > 0 || !r.tokens ? money(r.cost_usd) : "",
              r.tokens ? t(`토큰 ${count(r.tokens)}`, `${count(r.tokens)} tokens`) : "",
            ]
              .filter(Boolean)
              .join(", "),
          ],
        ].map(([k, x]) => (
          <span key={k}>
            <span className="sub">{k}</span> <b style={{ fontWeight: 600, fontVariantNumeric: "tabular-nums" }}>{x}</b>
          </span>
        ))}
        {r.error && r.status !== "rejected" && (
          <span className="cut grow" style={{ color: "var(--red-ink)" }}>
            {r.error}
          </span>
        )}
        {r.status === "rejected" && (
          <span className="cut grow">
            {t("반려 이유: ", "Rejected: ")}
            {r.error}
          </span>
        )}
      </div>
      {mode === "talk" ? (
        <TalkView v={v} step={step} agent={talk} />
      ) : mode === "code" ? (
        <CodeView run={id} total={{ lines: `${v.change?.lines ?? ""}${r.status}` }} />
      ) : (
        <div className="split">
          {mode === "map" ? (
            <PipelineMap
              steps={steps}
              triggers={triggers}
              crew={crew}
              status={status}
              marks={marks}
              selected={now}
              picked={agentIn(v, now, agent)}
              tools={<Legend status={status} />}
              onSelect={(s, a) => {
                setTab(a ? "talk" : "");
                go("runs", id, s, ...(a ? [a] : []));
              }}
            />
          ) : (
            <TimeView v={v} now={now} />
          )}
          <aside className="pane">
            {now && (
              <StepPane
                key={now}
                v={v}
                step={steps.find((s) => s.id === now) ?? steps[0]}
                agent={agentIn(v, now, agent)}
                chosen={tab}
                setTab={setTab}
                status={status[now]}
                again={() => setAgain(now)}
              />
            )}
          </aside>
        </div>
      )}
      {again && (
        <Again
          view={v}
          from={again}
          busy={busy}
          onClose={() => setAgain("")}
          onDone={async (s, note, clean) => {
            await act("runs.restart", { step: s, note, clean });
            setAgain("");
          }}
        />
      )}
    </div>
  );
}

const waited = (v: RunView) =>
  v.steps
    .filter((s) => v.pipeline.steps.some((x) => x.id === s.step && ["core/approval", "core/ask"].includes(x.use)))
    .reduce((n, s) => n + (Date.parse(s.ended_at ?? "") - Date.parse(s.started_at) || 0), 0) +
  (v.wait ? Date.now() - Date.parse(v.wait.created_at) : 0);

/** How far the work has come, in one look. */
function Progress({ steps, status }: { steps: Step[]; status: Record<string, string> }) {
  const n = (...s: string[]) => steps.filter((x) => s.includes(status[x.id])).length,
    done = n("done"),
    left = n("skipped");
  const kind: Record<string, string> = {
    done: "done",
    skipped: "skipped",
    running: "now",
    sleeping: "now",
    waiting: "human",
    failed: "bad",
    unclear: "bad",
  };
  const words = left
    ? t(`${steps.length}개 중 ${done}개 완료, ${left}개 건너뜀`, `${done} of ${steps.length} done, ${left} left out`)
    : t(`${steps.length}개 중 ${done}개 완료`, `${done} of ${steps.length} done`);
  return (
    <div className="progress">
      <span className="steps-line" aria-hidden>
        {steps.map((s) => (
          <i key={s.id} className={kind[status[s.id]] ?? ""} title={s.name || s.id} />
        ))}
      </span>
      <b>{words}</b>
    </div>
  );
}

/** What the colours on the map mean, with how many steps have each. */
function Legend({ status }: { status: Record<string, string> }) {
  const all = Object.values(status),
    n = (...s: string[]) => all.filter((x) => s.includes(x)).length;
  const rows: [string, string, number][] = [
    ["var(--go)", t("완료", "Done"), n("done")],
    ["var(--agent)", t("일하는 중", "Working"), n("running", "sleeping")],
    ["var(--human)", t("내 차례", "Your turn"), n("waiting")],
    ["var(--red)", t("실패", "Failed"), n("failed", "unclear")],
    ["var(--line2)", t("건너뜀", "Left out"), n("skipped")],
    ["var(--track)", t("남음", "To come"), n("later")],
  ];
  return rows
    .filter((r) => r[2])
    .map(([color, word, count]) => (
      <span className="key" key={word}>
        <i style={{ background: color }} />
        {word} <b>{count}</b>
      </span>
    ));
}

/** The agent that is looked at in a step: the one that was pressed, or else the first that has worked. */
function agentIn(v: RunView, step: string, agent?: string) {
  const s = v.pipeline.steps.find((x) => x.id === step),
    crew = s ? crewOf(v, s) : [];
  return (crew.find((c) => c.agent === agent) ?? crew[0])?.agent;
}

function StepPane({
  v,
  step,
  agent,
  chosen,
  setTab,
  status,
  again,
}: {
  v: RunView;
  step: Step;
  agent?: string;
  chosen: Tab | "";
  setTab: (tab: Tab) => void;
  status: string;
  again: () => void;
}) {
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
  const opts: [Tab, string][] = [
    ...(agent ? [["talk", t("대화", "Talk")] as [Tab, string]] : []),
    ["result", t("결과", "Result")],
    ...(checks.length ? [["checks", t("하네스", "Harness")] as [Tab, string]] : []),
    ...(agents.length ? [["told", t("전달된 내용", "Told")] as [Tab, string]] : []),
    ...(cur ? [["log", t("로그", "Log")] as [Tab, string]] : []),
  ];
  // An agent that is done can be asked. While it works, what it does is more telling.
  const tab = opts.find((o) => o[0] === chosen)?.[0] ?? (agent && !working ? "talk" : "result");
  return (
    <>
      <div style={{ padding: "16px 18px 10px", display: "flex", flexDirection: "column", gap: 10 }}>
        <div className="row">
          <h2 className="grow cut" style={{ fontSize: 16, fontWeight: 600 }}>
            {step.name || step.id}
          </h2>
          {cur && !["running", "waiting"].includes(status) && (
            <Button small icon="redo" onClick={again}>
              {t("여기부터 다시", "Again from here")}
            </Button>
          )}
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
        <div className="row">
          <Tabs value={tab} options={opts} onChange={setTab} />
          <span className="grow" />
          {tab === "talk" && (
            <Button
              small
              kind="ghost"
              icon="fit"
              name={t("대화 넓게 보기", "Talk on the whole page")}
              onClick={() => go("talk", v.run.id, step.id, agent!)}
            />
          )}
        </div>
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
      {tab === "talk" && <Talk key={agent} view={v} step={step.id} agent={agent!} place="map" />}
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
              : t("아직 시작하지 않았습니다.", "Not started yet.")}
          </p>
        )}
        {tab === "result" && (
          <>
            {names.approval.map((x, i) => (
              <div key={i} className="card" style={{ padding: "12px 14px" }}>
                <b style={{ fontWeight: 600 }}>{x.who === "weir" ? "Weir" : x.who}</b>{" "}
                <span className="sub">
                  {recordWord(x.what)}, {clock(x.at)}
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
                {cur.error}
              </div>
            )}
            {cur?.status === "sleeping" && (
              <div className="note">
                {cur.output?.reason || t("정한 시간까지 기다립니다", "Waiting for the set time")}
                {cur.wake_at && `, ${clock(cur.wake_at)}`}
              </div>
            )}
            {agents.map((a) => (
              <AgentLine key={a.id} a={a} v={v} />
            ))}
            {art && cur && !cur.stale ? (
              <Document a={art.data} />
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

/** Every agent that has worked on a run or on one step of it, in the order of the steps. */
function crewOf(v: RunView, only?: Step) {
  return (only ? [only] : v.pipeline.steps).flatMap((s) =>
    (s.agents ?? []).flatMap((u) => {
      const runs = v.agent_runs.filter((a) => a.step === s.id && a.agent === u.use),
        said = v.messages.filter((m) => m.step === s.id && m.agent === u.use);
      return runs.length ? [{ step: s, agent: u.use, last: runs[runs.length - 1], said }] : [];
    }),
  );
}
/** The conversation people most likely mean: the one that goes on, or the agent of the step they look at. */
function likely(v: RunView, step?: string) {
  const crew = crewOf(v),
    talked = [...crew].sort((a, b) => (b.said[b.said.length - 1]?.id ?? 0) - (a.said[a.said.length - 1]?.id ?? 0))[0];
  return (
    crew.find((c) => c.step.id === step) ??
    (talked?.said.length ? talked : undefined) ??
    crew.find((c) => c.step.id === v.wait?.payload.chat_with) ??
    crew.find((c) => c.last.status === "failed") ??
    crew.find((c) => c.step.writes === "code" && c.last.status !== "running") ??
    crew.filter((c) => c.last.status !== "running").pop() ??
    crew[0]
  );
}
function openTalk(v: RunView, step?: string) {
  const to = likely(v, step);
  if (to) go("talk", v.run.id, to.step.id, to.agent);
}

function TalkView({ v, step, agent }: { v: RunView; step?: string; agent?: string }) {
  const crew = crewOf(v),
    now = crew.find((c) => c.step.id === step && c.agent === agent) ?? likely(v, step);
  return (
    <div className="split">
      <nav className="people scroll" aria-label={t("이 실행에서 일한 에이전트", "Agents that worked on this run")}>
        {crew.map((c) => {
          const who = v.agents[c.agent],
            busy = c.last.status === "running" || c.said[c.said.length - 1]?.status === "pending",
            n = c.said.filter((m) => m.role === "person").length;
          return (
            <button
              type="button"
              key={`${c.step.id} ${c.agent}`}
              aria-current={c.step.id === now?.step.id && c.agent === now.agent}
              onClick={() => go("talk", v.run.id, c.step.id, c.agent)}
            >
              <Face who={who} />
              <span className="grow" style={{ minWidth: 0 }}>
                <span className="cut" style={{ display: "block", fontWeight: 550 }}>
                  {who?.name ?? c.agent}
                </span>
                <span className="sub cut" style={{ display: "block" }}>
                  {c.step.name || c.step.id}
                </span>
              </span>
              {busy ? (
                <span className="spin" style={{ width: 12, height: 12, color: "var(--blue-ink)" }} />
              ) : n ? (
                <span className="sub" title={t(`질문 ${n}개`, `${n} question${n > 1 ? "s" : ""}`)}>
                  {n}
                </span>
              ) : (
                c.last.status === "failed" && <i className="dot bad" title={t("끝내지 못함", "Not finished")} />
              )}
            </button>
          );
        })}
      </nav>
      {now ? (
        <Talk key={`${now.step.id} ${now.agent}`} view={v} step={now.step.id} agent={now.agent} place="page" />
      ) : (
        <Empty title={t("아직 일한 에이전트가 없습니다", "No agent has worked on this run yet")} />
      )}
    </div>
  );
}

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
          {modelWord(a.model)}
          {x?.runner === "demo" ? t(", 시연", ", demo") : ""}
          {a.rounds && a.rounds.length > 1
            ? t(`, 하네스에서 ${a.rounds.length - 1}번 고침`, `, sent back ${a.rounds.length - 1}× by its harness`)
            : ""}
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

function TimeView({ v, now }: { v: RunView; now?: string }) {
  const from = Date.parse(v.run.created_at),
    to = Math.max(from + 1000, Date.parse(v.run.ended_at ?? "") || Date.now()),
    pct = (x: string | number | null) =>
      (((typeof x === "number" ? x : x ? Date.parse(x) : Date.now()) - from) / (to - from)) * 100;
  if (!v.steps.length && !v.wait) return <Empty title={t("아직 시작하지 않았습니다", "Not started yet")} />;
  const people = (s: Step) => ["core/approval", "core/ask"].includes(s.use);
  return (
    <div className="grow scroll" style={{ padding: "14px 18px" }}>
      <div className="time">
        <span className="lbl sub">{t("스텝", "Step")}</span>
        <span className="sub row" style={{ justifyContent: "space-between" }}>
          <span>{clock(v.run.created_at)}</span>
          <span>{clock(new Date(to).toISOString())}</span>
        </span>
      </div>
      {v.pipeline.steps.map((s) => (
        <div
          key={s.id}
          role="button"
          tabIndex={0}
          className={`time hit ${now === s.id ? "sel" : ""}`}
          onClick={() => go("runs", v.run.id, s.id)}
          onKeyDown={(e) => {
            if (e.key === "Enter") go("runs", v.run.id, s.id);
          }}
        >
          <span className="lbl">
            <i
              className={`dot ${{ done: "ok", running: "run", sleeping: "run", waiting: "wait", failed: "bad", unclear: "bad" }[stepStatus(v, s)] ?? ""}`}
            />
            <span className="cut">{s.name || s.id}</span>
          </span>
          <span className="trk">
            {v.steps
              .filter((x) => x.step === s.id && x.status !== "skipped")
              .map((x) => (
                <i
                  key={x.id}
                  className={people(s) ? "human" : x.status === "failed" ? "bad" : ""}
                  style={{
                    left: `${pct(x.started_at)}%`,
                    width: `${Math.max(0.3, pct(x.ended_at) - pct(x.started_at))}%`,
                    opacity: x.stale ? 0.4 : 1,
                  }}
                  title={`${clock(x.started_at)} ${span(x.started_at, x.ended_at)}`}
                />
              ))}
            {v.wait?.step === s.id && <i className="human" style={{ left: `${pct(v.wait.created_at)}%`, right: 0 }} />}
          </span>
        </div>
      ))}
      <div className="row sub" style={{ paddingTop: 14, gap: 18 }}>
        <span className="key">
          <i style={{ background: "#5f92ec" }} />
          {t("에이전트와 자동 작업", "Agents and automation")}
        </span>
        <span className="key">
          <i style={{ background: "#8a6420" }} />
          {t("사람을 기다린 시간", "Waiting for a person")}
        </span>
        <span className="key">
          <i style={{ background: "var(--red)" }} />
          {t("실패", "Failed")}
        </span>
      </div>
    </div>
  );
}
