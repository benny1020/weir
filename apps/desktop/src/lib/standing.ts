// Where each step of a run stands. The bar, the map and the list of runs all go by this file,
// so that they can never tell different stories.
import type { IconName } from "../ui/icons";
import { toast } from "./core";
import type { AgentRun, Message, RunRow, RunView, Step } from "./types";
import { span, t } from "./words";

export type Standing =
  "done" | "open" | "running" | "sleeping" | "waiting" | "failed" | "unclear" | "skipped" | "stopped" | "later";
/** The run has gone past it. `open`: something in it has not passed and is looked at again. */
export const isOver = (s: Standing) => s === "done" || s === "open";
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
  standing(s.id, lastOf(v, s), {
    status: v.run.status,
    at: v.at,
    late: v.late,
    wait: v.wait,
  });
const lastOf = (v: RunView, s: Step) => {
  const last = v.steps.filter((x) => x.step === s.id && !x.stale).pop(),
    failed = last?.output?.all?.some?.((r: { failed?: string }) => r.failed);
  // Once the run is over, all of it has passed.
  return failed && last?.status === "done" && v.run.status !== "done" ? "open" : last?.status;
};
export const rowSteps = (r: RunRow) => r.steps.map((s) => ({ ...s, state: standing(s.id, s.status, r) }));

/** The colour of a step in the bar and in the legend. */
export const LINE: Record<Standing, string> = {
  done: "done",
  open: "human",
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
  const n = (s: Standing) => steps.filter((x) => (s === "done" ? isOver(x.state) : x.state === s)).length,
    left = n("skipped");
  const done = left
    ? t(
        `${steps.length}개 중 ${n("done")}개 완료, ${left}개 건너뜀`,
        `${n("done")} of ${steps.length} done, ${left} left out`,
      )
    : t(`${steps.length}개 중 ${n("done")}개 완료`, `${n("done")} of ${steps.length} done`);
  const s = steps.find((x) => !isOver(x.state) && !["skipped", "later"].includes(x.state));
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

interface Member {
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
          // Before a step has come again, what it did the last time says nothing.
          tries: last ? tries.length : 0,
          crew: Object.fromEntries(
            crewOf(v, s).map((c) => [c.agent, { state: last ? (c.last?.status ?? "later") : "later", said: asked(c) }]),
          ),
        },
      ];
    }),
  );

/** What a person is asked for: a sign, the words and a colour. */
export const waitWord = (w: { kind: string; payload?: any; status?: string }): [IconName, string, string] => {
  if (w.status === "approved")
    return [
      "clock",
      t("곧 진행합니다. 아직 취소할 수 있습니다", "Going on soon. You can still take it back"),
      "#0c8460",
    ];
  switch (w.kind) {
    case "approval": {
      const n = w.payload?.decisions?.length ?? 0;
      return ["hand", n ? t(`승인, 고를 것 ${n}개`, `Approve, ${n} to choose`) : t("승인", "Approve"), "#dc6803"];
    }
    case "question":
      return [
        "msg",
        t(
          `질문 ${w.payload?.questions?.length ?? 1}개`,
          `${w.payload?.questions?.length ?? 1} question${(w.payload?.questions?.length ?? 1) > 1 ? "s" : ""}`,
        ),
        "#026aa2",
      ];
    case "unclear":
      return ["alert", t("밖에 보낸 일이 끝났는지 확인", "Check whether something went through"), "#b42318"];
    case "limit":
      return ["alert", t("비용 상한에 닿음", "Reached its cost limit"), "#b54708"];
    default: {
      const why = {
        "sign-in": t("로그인이나 키가 필요합니다", "Needs a sign-in or a key"),
        model: t("모델을 쓸 수 없습니다", "The model cannot be used"),
        quota: t("사용 한도를 다 썼습니다", "The usage limit is reached"),
      }[w.payload?.need as string];
      return ["alert", why ?? t("멈춤, 어떻게 할지 정하기", "Stuck, decide what to do"), "#b42318"];
    }
  }
};

/** After going back: what became of the code, when it is not what one would expect. */
export function tellAboutCode(r?: { stays?: boolean; merged?: boolean }) {
  if (r?.merged)
    toast(
      t(
        "이미 병합된 일이라 최신 기준 브랜치에서 이어서 고칩니다. PR은 새로 만듭니다.",
        "This was merged already, so it goes on from the newest base branch, with a new pull request.",
      ),
    );
  else if (r?.stays)
    toast(
      t(
        "앞 스텝이 그 위에서 고쳐서, 이 스텝이 전에 쓴 코드가 일부 남아 있습니다. 모두 버리려면 앞 스텝부터 되돌리세요.",
        "Some code this step wrote before is still there, because a step in front was changed on top of it. To drop all of it, take the step in front back.",
      ),
      "bad",
    );
}
