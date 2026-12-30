// Dialogs and cards that several pages show.
import { useState } from "react";
import { type Reach, type Trouble, wayOf } from "../lib/access";
import { go, toast } from "../lib/core";
import { stepStatus } from "../lib/standing";
import type { RunView, Step } from "../lib/types";
import { t } from "../lib/words";
import { Button, Dialog, Labelled } from "../ui/parts";

type Redo = "top" | "before" | "start";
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
  const [step, setStep] = useState((able.find((s) => s.id === from) ?? able[able.length - 1] ?? steps[0]).id),
    [note, setNote] = useState(start),
    [how, setHow] = useState<Redo>("top");
  const i = how === "start" ? 0 : steps.findIndex((s) => s.id === step),
    again = steps
      .slice(i)
      .filter((s) => ["done", "open", "failed", "waiting", "unclear", "stopped"].includes(stepStatus(view, s))),
    // Also those that were cut off, as they may have gone through.
    out = steps
      .slice(i)
      .filter((s) => view.outside.includes(s.id) && ["done", "open", "unclear"].includes(stepStatus(view, s))),
    wait = view.wait?.kind === "failed" && !view.wait.payload.need && !view.wait.payload.broke ? view.wait : undefined,
    // Who turned the work down, when that was a later step. Its reasons go back as well.
    no = how === "start" ? undefined : steps.slice(i + 1).find((s) => s.id === wait?.step),
    names = (list: Step[]) => list.map((s) => s.name || s.id).join(", "),
    agent = steps[i]?.use === "core/agent",
    undone = steps[i]?.writes === "code" && ["failed", "stopped", "unclear"].includes(stepStatus(view, steps[i]));
  const ways: [Redo, string, string][] = [
    [
      "top",
      t("지금까지 한 일 위에서 고치기", "Change the work that is there"),
      undone
        ? t(
            "끝내지 못한 시도라서 그때 바꾼 코드는 남아 있지 않습니다. 에이전트가 하던 대화를 이어 가며 다시 만듭니다.",
            "The last try did not finish, so the code it changed is not there. The agent goes on in its conversation and makes it again.",
          )
        : agent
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
        {no && (
          <small>
            {t(
              `"${no.name || no.id}"에서 나온 지적은 함께 전달됩니다. 덧붙일 말만 적으세요.`,
              `What "${no.name || no.id}" found goes back with it, so add only what is missing.`,
            )}
          </small>
        )}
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
              {t(
                "병합까지 됐다면 최신 코드에서 이어 고치고 PR을 새로 만듭니다.",
                "If it was merged, it goes on from the newest code with a new pull request.",
              )}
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

/** One press on a small button must not end the work of hours. */
export const StopRun = ({ busy, onClose, onStop }: { busy: boolean; onClose: () => void; onStop: () => void }) => (
  <Dialog title={t("이 실행을 중단할까요?", "Stop this run?")} onClose={onClose}>
    <p style={{ color: "var(--ink2)" }}>
      {t(
        "일하던 에이전트가 멈춥니다. 지금까지 한 일과 브랜치는 남고, 나중에 앞 스텝으로 돌아가 이어 갈 수 있습니다.",
        "The agent that is working stops. What was done and the branch stay, and later you can go back to a step and go on from there.",
      )}
    </p>
    <div className="row">
      <Button className="stop" busy={busy} onClick={onStop}>
        {t("실행 중단", "Stop the run")}
      </Button>
      <Button kind="ghost" onClick={onClose}>
        {t("그만두기", "Cancel")}
      </Button>
    </div>
  </Dialog>
);

/** Something on this computer stands in the way. Say what to do, and try again afterwards. */
export function Need({
  p,
  busy,
  onRetry,
  retry,
}: {
  p: Reach & { need: Trouble; message: string };
  busy: boolean;
  onRetry: () => void;
  retry?: string;
}) {
  const way = wayOf(p),
    command = way.command(p, p.need),
    // The tools say it in their own words: "resets at 11:44 AM", "try again in 3 hours".
    until = /(?:resets?|try again|available again)\s+(?:at |on )?([^.|\n]{2,40})/i.exec(p.message)?.[1]?.trim();
  return (
    <>
      <p style={{ fontSize: 15 }}>
        {p.need === "quota" && until && (
          <b style={{ fontWeight: 600 }}>{t(`풀리는 때: ${until}. `, `Available again: ${until}. `)}</b>
        )}
        {way.says(p)[p.need]}
      </p>
      {command && (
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
      <details className="more sub">
        <summary>{t("받은 오류", "The error")}</summary>
        <p className="mono" style={{ overflowWrap: "anywhere", marginTop: 6 }}>
          {p.message}
        </p>
      </details>
    </>
  );
}
