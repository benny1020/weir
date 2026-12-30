import { useEffect, useState } from "react";
import { call, go, openUrl, refresh, useAction, useCore, useTick } from "../lib/core";
import { stepStatus, tellAboutCode } from "../lib/standing";
import { namesOf, partsOf, together } from "../lib/places";
import type { Json, RunView, Step } from "../lib/types";
import { clock, span, statusKind, statusWord, t } from "../lib/words";
import { PipelineMap } from "../ui/Map";
import { Button, Empty, Loading, Problem, Seg } from "../ui/parts";
import { Legend, Progress } from "../ui/Progress";
import { useRunMap } from "../ui/runMap";
import { Again, StopRun } from "./Dialogs";
import { CodeView } from "./Review";
import { paid, RunPane, StepPane, type Tab } from "./RunPane";

/** A run as its pipeline: how far it has come, and beside it the step or the agent that was pressed. */
export function RunPage({ id, step, agent }: { id: number; step?: string; agent?: string }) {
  const { data: v, error } = useCore<RunView>("runs.get", { id }),
    [mode, setMode] = useState<"map" | "time" | "code">("map"),
    [tab, setTab] = useState<Tab | "">(""),
    [wide, setWide] = useState(false),
    [again, setAgain] = useState(""),
    [stopping, setStopping] = useState(false),
    [busy, run] = useAction();
  const live = !!v && ["running", "queued", "sleeping", "waiting"].includes(v.run.status);
  useTick(1000, live);
  const { status, crew, steps, triggers, marks } = useRunMap(v);
  useEffect(() => {
    // Esc closes what is open: first the wide talk, then the step.
    const key = (e: KeyboardEvent) => {
      if (
        e.key !== "Escape" ||
        e.isComposing ||
        e.defaultPrevented ||
        document.querySelector("dialog[open], [role=dialog]") ||
        !step
      )
        return;
      const box = e.target as HTMLElement;
      // From a message the first Esc only leaves the box: it also ends the choice of a character in some languages.
      if (box.matches("textarea, input")) return box.blur();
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
    from = localStorage.getItem("weir-back") === v.pipeline.id ? ["history", v.pipeline.id] : ["runs"],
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
  const pr = v.steps.map((s) => s.output?.url).find((u) => typeof u === "string" && u.startsWith("https://")),
    // With several repositories it is not clear which one is meant.
    whose = partsOf(v).find((p) => p.url === pr);
  // Where it can go on from: the steps it has come to, up to the last one.
  const able = steps.filter((s) => s.use !== "core/approval" && status[s.id] !== "later" && status[s.id] !== "skipped");
  const ended = ["done", "failed", "rejected", "stopped"].includes(r.status);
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
            {v.repository && `${together(v.repository.name, namesOf(v))}, `}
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
        {!(wide && talk) && (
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
        )}
        {pr && (
          // A step says where it is, so say where the press leads.
          <Button icon="ext" title={pr} onClick={() => openUrl(pr)}>
            {whose
              ? `${whose.name} PR${whose.number ? ` #${whose.number}` : ""}`
              : new URL(pr).hostname === "github.com"
                ? "PR"
                : `PR (${new URL(pr).hostname})`}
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
          // Away from the button that people press most.
          <Button kind="ghost" className="bad" style={{ marginRight: 12 }} onClick={() => setStopping(true)}>
            {t("중단", "Stop")}
          </Button>
        )}
        {["stopped", "failed", "rejected"].includes(r.status) && !!able.length && (
          <Button icon="undo" onClick={() => setAgain(able.at(-1)!.id)}>
            {t("앞 스텝에서 이어 가기", "Go on from a step")}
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
        <span>
          <span className="sub">{ended ? t("걸린 시간", "Took") : t("지금까지", "So far")}</span>{" "}
          <b className="figure">{span(r.created_at, r.ended_at)}</b>
        </span>
        <span>
          <span className="sub">{t("비용", "Cost")}</span> <b className="figure">{paid(r)}</b>
        </span>
      </div>
      {mode === "code" ? (
        <CodeView v={v} total={{ lines: `${v.change?.lines ?? ""}${r.status}` }} />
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
              <RunPane v={v} pick={pick} onCode={() => setMode("code")} link={pr} />
            )}
          </aside>
        </div>
      )}
      {stopping && !ended && (
        <StopRun
          busy={busy}
          onClose={() => setStopping(false)}
          onStop={() => act("runs.stop").then(() => setStopping(false))}
        />
      )}
      {again && (
        <Again
          view={v}
          from={again}
          busy={busy}
          onClose={() => setAgain("")}
          onDone={async (s, note, how) => {
            await run(async () => {
              tellAboutCode(await call("runs.restart", { id, step: s, note, how }));
              refresh("runs.", "waits.", "overview");
              // Not after a failure, or what was written would be lost.
              setAgain("");
            });
          }}
        />
      )}
    </div>
  );
}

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
