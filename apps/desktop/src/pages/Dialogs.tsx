// Dialogs and cards that several pages show.
import { useState } from "react";
import { go, toast } from "../lib/core";
import { stepStatus } from "../lib/standing";
import type { Json, RunView, Step } from "../lib/types";
import { t } from "../lib/words";
import { Button, Dialog, Labelled } from "../ui/parts";

export type Redo = "top" | "before" | "start";
/** Going back to a step, also in a run that ended long ago. */
export function Again({
  view,
  until,
  busy,
  onClose,
  onDone,
  from,
  start = "",
}: {
  view: RunView;
  /** What should be different, when a conversation came to that already. */
  start?: string;
  until?: string;
  busy: boolean;
  onClose: () => void;
  onDone: (step: string, note: string, how: Redo) => void;
  from?: string;
}) {
  const steps = view.pipeline.steps,
    last = until ? steps.findIndex((s) => s.id === until) : steps.length;
  const able = steps.filter((s, i) => i < last && s.use !== "core/approval" && stepStatus(view, s) !== "later");
  const [step, setStep] = useState(from ?? able[able.length - 1]?.id ?? steps[0].id),
    [note, setNote] = useState(start),
    [how, setHow] = useState<Redo>("top");
  const i = how === "start" ? 0 : steps.findIndex((s) => s.id === step),
    again = steps.slice(i).filter((s) => ["done", "failed", "waiting"].includes(stepStatus(view, s))),
    out = again.filter((s) => view.outside.includes(s.id) && stepStatus(view, s) === "done"),
    names = (list: Step[]) => list.map((s) => s.name || s.id).join(", "),
    agent = steps[i]?.use === "core/agent";
  const ways: [Redo, string, string][] = [
    [
      "top",
      t("지금까지 한 일 위에서 고치기", "Change the work that is there"),
      agent
        ? t(
            "이 스텝의 에이전트가 하던 대화를 이어 가며 필요한 곳만 바꿉니다.",
            "The agent of this step goes on in its own conversation and changes only what it has to.",
          )
        : t("코드를 그대로 두고 이 스텝부터 다시 합니다.", "The code stays, and it runs again from this step."),
    ],
    [
      "before",
      t("이 스텝 전으로 되돌리고 다시", "Take this step back and do it again"),
      t(
        "이 스텝부터 바뀐 코드를 버리고, 에이전트가 새로 시작합니다.",
        "Code changed from this step on is thrown away, and the agent starts afresh.",
      ),
    ],
    [
      "start",
      t("모두 버리고 처음부터", "Throw everything away and start over"),
      t("브랜치의 변경과 산출물을 모두 버립니다.", "Every change on the branch and every result is thrown away."),
    ],
  ];
  return (
    <Dialog title={t("앞 스텝으로 돌아가기", "Go back to a step")} onClose={onClose}>
      <Labelled label={t("어느 스텝부터", "From which step")}>
        <select
          value={how === "start" ? steps[0].id : step}
          disabled={how === "start"}
          onChange={(e) => setStep(e.target.value)}
        >
          {(how === "start" ? steps.slice(0, 1) : able).map((s) => (
            <option key={s.id} value={s.id}>
              {s.name || s.id}
            </option>
          ))}
        </select>
      </Labelled>
      <Labelled label={t("이번에는 무엇을 다르게 할까요?", "What should be different this time?")}>
        <textarea rows={start ? 7 : 3} value={note} onChange={(e) => setNote(e.target.value)} />
      </Labelled>
      <div className="col" style={{ gap: 8 }} role="radiogroup" aria-label={t("돌아가는 방법", "How to go back")}>
        {ways.map(([k, name, help]) => (
          <label key={k} className="pick" style={{ alignItems: "flex-start" }}>
            <input type="radio" name="how" checked={how === k} onChange={() => setHow(k)} style={{ marginTop: 3 }} />
            <span>
              {name}
              <span className="sub" style={{ display: "block" }}>
                {help}
              </span>
            </span>
          </label>
        ))}
      </div>
      {again.length > 0 && (
        <div className="note wait">
          {t("다시 하는 스텝: ", "Done again: ")}
          {names(again)}
          {out.length > 0 && (
            <>
              <br />
              {t(
                `이미 밖에 반영된 일은 되돌리지 않습니다: ${names(out)}`,
                `What already happened outside is not undone: ${names(out)}`,
              )}{" "}
              {t("이미 병합했다면 새 업무로 시작하는 편이 안전합니다.", "If it was merged, new work is the safer way.")}
            </>
          )}
        </div>
      )}
      <div className="row">
        <Button kind="pri" busy={busy} onClick={() => onDone(step, note, how)}>
          {t("다시 실행", "Run again")}
        </Button>
        <Button kind="ghost" onClick={onClose}>
          {t("그만두기", "Cancel")}
        </Button>
      </div>
    </Dialog>
  );
}

/** Something on this computer stands in the way. Say what to do, and try again afterwards. */
export function Need({ p, busy, onRetry, retry }: { p: Json; busy: boolean; onRetry: () => void; retry?: string }) {
  const claude = p.runner === "claude-code",
    tool = claude ? "Claude Code" : p.runner === "codex" ? "Codex" : p.runner;
  const command = {
    "sign-in": claude ? "claude auth login" : "codex login",
    model: p.update ?? (claude ? "claude update" : "npm install -g @openai/codex@latest"),
  }[p.need as "sign-in" | "model"];
  const quota = p.need === "quota";
  return (
    <>
      <p style={{ fontSize: 15 }}>
        {quota
          ? t(
              `${p.connection ? `연결 "${p.connection}"` : tool}의 사용 한도를 다 썼습니다. 풀리는 시간이 지난 뒤 이어 가거나, 에이전트를 다른 모델로 바꾸세요. 한 일은 그대로 있습니다.`,
              `${p.connection ? `The connection "${p.connection}"` : tool} has used up its limit. Go on when it is available again, or give the agent another model. Nothing that was done is lost.`,
            )
          : p.connection
            ? p.need === "sign-in"
              ? t(
                  `연결 "${p.connection}"의 키를 받아 주지 않습니다.`,
                  `The connection "${p.connection}" refuses its key.`,
                )
              : t(
                  `연결 "${p.connection}"에서 ${p.model} 모델을 쓸 수 없습니다.`,
                  `The connection "${p.connection}" does not have ${p.model}.`,
                )
            : p.need === "sign-in"
              ? t(
                  `${tool} 로그인이 없거나 만료됐습니다. 터미널에서 다시 로그인한 뒤 이어 가세요.`,
                  `${tool} is not signed in, or its sign-in has expired. Sign in again in a terminal, then go on.`,
                )
              : t(
                  `${tool}에서 ${p.model} 모델을 쓸 수 없습니다. 도구가 오래됐다면 올린 뒤 이어 가고, 아니면 에이전트의 모델을 바꾸세요.`,
                  `${tool} cannot use ${p.model}. Update the tool if it is old, or give the agent another model.`,
                )}
      </p>
      {quota && (
        <p className="note" style={{ margin: 0 }}>
          {p.message}
        </p>
      )}
      {!p.connection && !quota && (
        <div className="row card" style={{ padding: "8px 8px 8px 14px" }}>
          <code className="mono grow">{command}</code>
          <Button
            small
            onClick={() => {
              void navigator.clipboard.writeText(command);
              toast(t("복사했습니다", "Copied"));
            }}
          >
            {t("복사", "Copy")}
          </Button>
        </div>
      )}
      <div className="row wrap">
        <Button kind="pri" busy={busy} onClick={onRetry}>
          {retry ?? t("이 스텝 다시 하기", "Try this step again")}
        </Button>
        <Button onClick={() => go("settings", "models")}>{t("모델 연결 보기", "Model connections")}</Button>
      </div>
      <details className="sub">
        <summary style={{ cursor: "pointer" }}>{t("받은 오류", "The error")}</summary>
        <p className="mono" style={{ overflowWrap: "anywhere", marginTop: 6 }}>
          {p.message}
        </p>
      </details>
    </>
  );
}
