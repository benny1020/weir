import { useEffect, useMemo, useState } from "react";
import { call, go, recall, refresh, useAction, useCore, useTick } from "../lib/core";
import { modelWord } from "../lib/crew";
import type { Crew } from "../lib/map";
import { marksOf, stepStatus } from "../lib/standing";
import type { Json, RunView, Step } from "../lib/types";
import { clock, count, money, span, statusKind, statusWord, t } from "../lib/words";
import { PipelineMap } from "../ui/Map";
import { Button, Empty, Loading, Problem, Seg, providerOf } from "../ui/parts";
import { Legend, Progress } from "../ui/Progress";
import { Again } from "./Dialogs";
import { CodeView } from "./Review";
import { RunPane, StepPane, type Tab } from "./RunPane";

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

/** A run as its pipeline: how far it has come, and beside it the step or the agent that was pressed. */
export function RunPage({ id, step, agent }: { id: number; step?: string; agent?: string }) {
  const { data: v, error } = useCore<RunView>("runs.get", { id }),
    [mode, setMode] = useState<"map" | "time" | "code">("map"),
    [tab, setTab] = useState<Tab | "">(""),
    [wide, setWide] = useState(false),
    [again, setAgain] = useState(""),
    [busy, run] = useAction();
  const live = !!v && ["running", "queued", "sleeping", "waiting"].includes(v.run.status);
  useTick(1000, live);
  const { status, crew, steps, triggers, marks } = useRunMap(v);
  useEffect(() => {
    // Esc closes what is open: first the wide talk, then the step.
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("dialog[open], [role=dialog]") || !step)
        return;
      if (wide) setWide(false);
      else go("runs", id);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [id, step, wide]);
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
    picked = steps.find((s) => s.id === step),
    from = recall("runs back") === v.pipeline.id ? ["history", v.pipeline.id] : ["runs"],
    talk = picked && (tab || "talk") === "talk";
  // What was pressed stays open, whatever the run does meanwhile.
  const pick = (s: string, a?: string) => {
    setTab(a ? "talk" : "");
    go("runs", id, s, ...(a ? [a] : []));
  };
  const act = (m: string, more: Json = {}) =>
    run(async () => {
      await call(m, { id, ...more });
      refresh("runs.", "waits.", "overview");
    });
  const line = steps.map((s) => ({ id: s.id, name: s.name, state: status[s.id] }));
  const pr = v.steps.map((s) => s.output?.url).find((u) => typeof u === "string" && u.startsWith("https://"));
  const ended = ["done", "failed", "rejected", "stopped"].includes(r.status);
  const human = v.steps.length ? waited(v) : 0,
    total = (Date.parse(r.ended_at ?? "") || Date.now()) - Date.parse(r.created_at);
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <Button
          kind="ghost"
          icon="undo"
          name={from.length > 1 ? t("이력으로", "Back to the history") : t("실행 목록으로", "Back to runs")}
          onClick={() => go(...from)}
        />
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
          value={mode}
          onChange={setMode}
          options={[
            ["map", t("지도", "Map")],
            ["time", t("시간", "Time")],
            ...(v.repository ? [["code", t("코드", "Code")] as ["code", string]] : []),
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
        <Progress steps={line} status={r.status} />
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
          ...(v.talk.n
            ? [
                [
                  t("대화", "Talks"),
                  [
                    money(v.talk.cost_usd),
                    v.talk.tokens && t(`토큰 ${count(v.talk.tokens)}`, `${count(v.talk.tokens)} tokens`),
                  ]
                    .slice(v.talk.cost_usd || !v.talk.tokens ? 0 : 1)
                    .filter(Boolean)
                    .join(", "),
                ],
              ]
            : []),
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
      {mode === "code" ? (
        <CodeView run={id} total={{ lines: `${v.change?.lines ?? ""}${r.status}` }} />
      ) : (
        <div className={`split ${wide && talk ? "wide" : ""}`}>
          {mode === "map" ? (
            <PipelineMap
              steps={steps}
              triggers={triggers}
              crew={crew}
              status={status}
              marks={marks}
              selected={picked?.id}
              picked={picked && (agent ?? picked.agents?.[0]?.use)}
              focus={picked?.id ?? v.at ?? undefined}
              tools={<Legend steps={line} />}
              onSelect={pick}
            />
          ) : (
            <TimeView v={v} now={picked?.id} pick={pick} />
          )}
          <aside className="pane" aria-label={picked ? picked.name || picked.id : t("실행 요약", "About this run")}>
            {picked ? (
              <StepPane
                key={picked.id}
                v={v}
                step={picked}
                agent={agent}
                chosen={tab}
                setTab={setTab}
                wide={wide}
                setWide={setWide}
                onCode={() => setMode("code")}
                again={() => setAgain(picked.id)}
              />
            ) : (
              <RunPane v={v} pick={pick} />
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
          onDone={async (s, note, how) => {
            await act("runs.restart", { step: s, note, how });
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

const DOT: Record<string, string> = {
  done: "ok",
  running: "run",
  sleeping: "run",
  waiting: "wait",
  failed: "bad",
  unclear: "bad",
};
function TimeView({ v, now, pick }: { v: RunView; now?: string; pick: (step: string) => void }) {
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
          onClick={() => pick(s.id)}
          onKeyDown={(e) => {
            if (e.key === "Enter") pick(s.id);
          }}
        >
          <span className="lbl">
            <i className={`dot ${DOT[stepStatus(v, s)] ?? ""}`} />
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
