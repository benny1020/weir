import { startDemo } from "../App";
import { go, useAction, useCore, useTick } from "../lib/core";
import type { Wait } from "../lib/types";
import { ago, t } from "../lib/words";
import { Icon, type IconName } from "../ui/icons";
import { Button, Empty, Loading } from "../ui/parts";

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
    default:
      return ["alert", t("멈춤, 어떻게 할지 정하기", "Stuck, decide what to do"), "#b42318"];
  }
};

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
