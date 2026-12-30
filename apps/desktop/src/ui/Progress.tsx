import { LINE, type Standing, progress } from "../lib/standing";
import { t } from "../lib/words";

type Steps = { id: string; name?: string; state: Standing }[];

/** One field for each step, in the colours of the map. */
export const StepsLine = ({ steps }: { steps: Steps }) => (
  <span className="steps-line" aria-hidden>
    {steps.map((s) => (
      <i key={s.id} className={LINE[s.state]} title={s.name || s.id} />
    ))}
  </span>
);

/** How far the work has come, in one look. */
export function Progress({ steps, status }: { steps: Steps; status: string }) {
  const p = progress(steps, status);
  return (
    <div className="progress">
      <StepsLine steps={steps} />
      <b>{p.done}</b>
      {p.now && <span className={p.stuck ? "stuck" : "at"}>{p.now}</span>}
    </div>
  );
}

/** What the colours on the map mean, with how many steps have each. */
export function Legend({ steps }: { steps: Steps }) {
  const n = (...s: Standing[]) => steps.filter((x) => s.includes(x.state)).length;
  const rows: [string, string, number][] = [
    ["done", t("완료", "Done"), n("done")],
    ["human", t("다시 검사", "Checked again later"), n("open")],
    ["now", t("일하는 중", "Working"), n("running")],
    ["now", t("시간 기다림", "Waiting for its time"), n("sleeping")],
    ["human", t("내 차례", "Your turn"), n("waiting")],
    ["bad", t("실패", "Failed"), n("failed")],
    ["bad", t("확인 필요", "Needs a look"), n("unclear")],
    ["halt", t("여기서 멈춤", "Stopped here"), n("stopped")],
    ["skipped", t("건너뜀", "Left out"), n("skipped")],
    ["", t("남음", "To come"), n("later")],
  ];
  return rows
    .filter((r) => r[2])
    .map(([look, word, count]) => (
      <span className="key steps-line" key={word}>
        <i className={look} />
        {word} <b>{count}</b>
      </span>
    ));
}
