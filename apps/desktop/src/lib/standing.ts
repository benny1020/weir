// Where each step of a run stands. The bar, the map and the list of runs all go by this file,
// so that they can never tell different stories.
import type { AgentRun, Message, RunRow, RunView, Step } from "./types";
import { span, t } from "./words";

export type Standing =
  "done" | "running" | "sleeping" | "waiting" | "failed" | "unclear" | "skipped" | "stopped" | "later";
interface Place {
  status: string;
  at: string | null;
  late: string[];
  wait: { step: string; kind: string } | null;
}

export function standing(id: string, last: string | null | undefined, run: Place): Standing {
  if (run.wait?.step === id)
    return run.wait.kind === "failed" ? "failed" : run.wait.kind === "unclear" ? "unclear" : "waiting";
  if (run.at === id && ["stopped", "paused", "rejected"].includes(run.status)) return "stopped";
  // Left out at first, and still to be done after all.
  if (run.late.includes(id) && run.at !== id) return "later";
  if (!last || ["cancelled", "interrupted", "asked"].includes(last))
    return run.at === id && run.status === "running" ? "running" : "later";
  return last as Standing;
}
export const stepStatus = (v: RunView, s: Step): Standing =>
  standing(s.id, v.steps.filter((x) => x.step === s.id && !x.stale).pop()?.status, {
    status: v.run.status,
    at: v.at,
    late: v.late,
    wait: v.wait,
  });
export const rowSteps = (r: RunRow) => r.steps.map((s) => ({ ...s, state: standing(s.id, s.status, r) }));

/** The colour of a step in the bar and in the legend. */
export const LINE: Record<Standing, string> = {
  done: "done",
  running: "now",
  sleeping: "now",
  waiting: "human",
  failed: "bad",
  unclear: "bad",
  skipped: "skipped",
  stopped: "halt",
  later: "",
};

/** How much is done, and where the run is, in words. */
export function progress(
  steps: { id: string; name?: string; state: Standing }[],
  status: string,
): { done: string; now: string; stuck: boolean } {
  const n = (s: Standing) => steps.filter((x) => x.state === s).length,
    left = n("skipped");
  const done = left
    ? t(
        `${steps.length}개 중 ${n("done")}개 완료, ${left}개 건너뜀`,
        `${n("done")} of ${steps.length} done, ${left} left out`,
      )
    : t(`${steps.length}개 중 ${n("done")}개 완료`, `${n("done")} of ${steps.length} done`);
  const s = steps.find((x) => !["done", "skipped", "later"].includes(x.state));
  if (status === "queued") return { done, now: t("순서를 기다림", "Waiting for its turn"), stuck: false };
  if (!s) return { done, now: "", stuck: false };
  const name = s.name || s.id,
    halted = { paused: t("일시 정지", "paused"), rejected: t("반려", "rejected") }[status] ?? t("중단", "stopped");
  const now = {
    running: t(`지금: ${name}`, `Now: ${name}`),
    sleeping: t(`지금: ${name}, 정한 시간을 기다림`, `Now: ${name}, waiting for the set time`),
    waiting: t(`지금: ${name}, 사람을 기다림`, `Now: ${name}, waiting for a person`),
    failed: t(`멈춘 곳: ${name}, 실패`, `Stuck at: ${name}, failed`),
    unclear: t(`멈춘 곳: ${name}, 확인 필요`, `Stuck at: ${name}, needs a look`),
    stopped: t(`멈춘 곳: ${name}, ${halted}`, `Ended at: ${name}, ${halted}`),
  }[s.state as "running"];
  return { done, now, stuck: ["failed", "unclear", "stopped"].includes(s.state) };
}

export interface Member {
  step: Step;
  agent: string;
  /** Its latest work in this run, if it has done any. */
  last?: AgentRun;
  said: Message[];
}
/** The agents of a run or of one step of it, in the order of the steps. */
export function crewOf(v: RunView, only?: Step): Member[] {
  return (only ? [only] : v.pipeline.steps).flatMap((step) =>
    (step.agents ?? []).map((u) => ({
      step,
      agent: u.use,
      last: v.agent_runs.filter((a) => a.step === step.id && a.agent === u.use).pop(),
      said: v.messages.filter((m) => m.step === step.id && m.agent === u.use),
    })),
  );
}
export const asked = (m: Member) => m.said.filter((x) => x.role === "person").length;

export interface Mark {
  /** How long the step took, or since when it goes on. */
  took?: string;
  since?: string;
  tries: number;
  /** By agent: how its work stands and how many questions people have asked it. */
  crew: Record<string, { state: string; said: number }>;
}
/** What the map shows of a run beyond the pipeline itself. */
export const marksOf = (v: RunView): Record<string, Mark> =>
  Object.fromEntries(
    v.pipeline.steps.map((s) => {
      const tries = v.steps.filter((x) => x.step === s.id && x.status !== "skipped"),
        last = tries.filter((x) => !x.stale).pop();
      return [
        s.id,
        {
          took: last?.ended_at ? span(last.started_at, last.ended_at) : undefined,
          since: last && !last.ended_at ? last.started_at : undefined,
          tries: tries.length,
          crew: Object.fromEntries(
            crewOf(v, s).map((c) => [c.agent, { state: last ? (c.last?.status ?? "later") : "later", said: asked(c) }]),
          ),
        },
      ];
    }),
  );
