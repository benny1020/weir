import { go, startDemo, useAction, useCore, useTick } from "../lib/core";
import { together } from "../lib/places";
import type { RunRow, Wait } from "../lib/types";
import { isOver, rowSteps, waitWord } from "../lib/standing";
import { ago, statusKind, statusWord, t } from "../lib/words";
import { Icon } from "../ui/icons";
import { Button, Empty, Loading } from "../ui/parts";
import { StepsLine } from "../ui/Progress";

const NOW = ["running", "queued", "sleeping", "paused"],
  OVER = ["done", "failed", "rejected", "stopped"];

export function InboxPage() {
  useTick(30_000);
  const { data } = useCore<Wait[]>("waits.list"),
    { data: now } = useCore<RunRow[]>("runs.list", { status: NOW, limit: 20 }),
    { data: over } = useCore<RunRow[]>("runs.list", { status: OVER, limit: 5 }),
    [busy, run] = useAction();
  const decide = data?.filter((w) => w.kind === "approval" || w.kind === "question") ?? [],
    stuck = data?.filter((w) => !decide.includes(w)) ?? [];
  const list = (title: string, items: Wait[]) =>
    items.length > 0 && (
      <section className="sect" key={title}>
        <h3>{title}</h3>
        <div className="card list" style={{ padding: 6 }}>
          {items.map((w) => {
            const [icon, what, color] = waitWord(w),
              step = w.payload?.artifacts?.[0]?.title;
            const late = w.due_at && Date.parse(w.due_at) - Date.now() < 3_600_000;
            return (
              <button type="button" key={w.id} className="item" onClick={() => go("inbox", w.id)}>
                <span className="tile" style={{ background: color }}>
                  <Icon name={icon} size={17} width={2} />
                </span>
                <span className="grow">
                  <b className="cut" style={{ display: "block", fontWeight: 600 }}>
                    {w.title}
                  </b>
                  <span className="sub">
                    {what}
                    {w.kind === "approval" && step && step !== w.title ? `: ${step}` : ""}
                  </span>
                </span>
                <span className="sub" style={{ textAlign: "right" }}>
                  {w.repository && (
                    <span style={{ display: "block" }} title={[w.repository, ...(w.along ?? [])].join(", ")}>
                      {together(w.repository, w.along)}
                    </span>
                  )}
                  {w.due_at ? (
                    <span style={{ color: late ? "var(--red-ink)" : undefined }}>{ago(w.due_at)}</span>
                  ) : (
                    ago(w.created_at)
                  )}
                </span>
                <Icon name="right" size={15} />
              </button>
            );
          })}
        </div>
      </section>
    );
  const runs = (title: string, items: RunRow[] = []) =>
    items.length > 0 && (
      <section className="sect">
        <h3>{title}</h3>
        <div className="card list" style={{ padding: 6 }}>
          {items.map((r) => (
            <Work key={r.id} r={r} />
          ))}
        </div>
      </section>
    );
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1>{t("내 할 일", "For you")}</h1>
      </div>
      {!data || !now || !over ? (
        <Loading />
      ) : !data.length && !now.length && !over.length ? (
        <Empty title={t("기다리는 일이 없습니다", "Nothing is waiting for you")}>
          <p>
            {t(
              "승인할 것이나 질문이 생기면 여기에 나타나고, 바탕화면으로 알려 드립니다.",
              "Approvals and questions show up here, and on your desktop.",
            )}
          </p>
          <div className="row">
            <Button kind="pri" onClick={() => go("start")}>
              {t("새 업무 시작", "Start work")}
            </Button>
            <Button busy={busy} onClick={() => run(() => startDemo())}>
              {t("시연 보기", "See a demo")}
            </Button>
            <Button busy={busy} onClick={() => run(() => startDemo("anthropic"))}>
              {t("Anthropic 방식 시연", "Demo of how Anthropic works")}
            </Button>
          </div>
        </Empty>
      ) : (
        <div className="body scroll">
          <div style={{ maxWidth: 820, margin: "0 auto", display: "flex", flexDirection: "column", gap: 26 }}>
            {list(t("내가 결정할 일", "Yours to decide"), decide)}
            {list(t("멈춘 일", "Stuck"), stuck)}
            {!data.length && (
              <p className="row sub">
                <Icon name="check" size={15} width={2} />
                {t(
                  "지금 결정할 일은 없습니다. 생기면 바탕화면으로 알려 드립니다.",
                  "Nothing to decide right now. You are told on your desktop when there is.",
                )}
              </p>
            )}
            {runs(t("진행 중", "Going on"), now)}
            {runs(t("최근에 끝난 일", "Finished lately"), over)}
          </div>
        </div>
      )}
    </div>
  );
}

/** One piece of work: what it is, how far it has come, and since when. */
function Work({ r }: { r: RunRow }) {
  const steps = rowSteps(r),
    at = steps.find((s) => !isOver(s.state) && !["skipped", "later"].includes(s.state)),
    going = NOW.includes(r.status);
  return (
    <button type="button" className="item" onClick={() => go("runs", r.id)}>
      <span className="grow">
        <b className="cut" style={{ display: "block", fontWeight: 600 }}>
          {r.title}
        </b>
        <span className="sub cut" style={{ display: "block" }}>
          {[together(r.repository, r.along), r.name].filter(Boolean).join(", ")}
        </span>
      </span>
      <span className="far">
        <StepsLine steps={steps} />
        {going && at ? (
          <span className="sub cut">{at.name || at.id}</span>
        ) : (
          <span className={`sub ${statusKind(r.status)}`}>{statusWord(r.status)}</span>
        )}
      </span>
      <span className="sub when">{ago(r.ended_at ?? r.created_at)}</span>
      <Icon name="right" size={15} />
    </button>
  );
}
