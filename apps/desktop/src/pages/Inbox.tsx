import { go, startDemo, useAction, useCore, useTick } from "../lib/core";
import type { Wait } from "../lib/types";
import { waitWord } from "../lib/standing";
import { ago, t } from "../lib/words";
import { Icon } from "../ui/icons";
import { Button, Empty, Loading } from "../ui/parts";

export function InboxPage() {
  useTick(30_000);
  const { data } = useCore<Wait[]>("waits.list"),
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
                  {w.repository && <span style={{ display: "block" }}>{w.repository}</span>}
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
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1>{t("내 할 일", "For you")}</h1>
      </div>
      {!data ? (
        <Loading />
      ) : !data.length ? (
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
          </div>
        </div>
      )}
    </div>
  );
}
