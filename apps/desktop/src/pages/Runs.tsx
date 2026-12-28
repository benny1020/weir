import { useMemo, useState } from "react";
import { go, useCore, useTick } from "../lib/core";
import type { RunRow } from "../lib/types";
import { ago, money, span, statusKind, statusWord, t } from "../lib/words";
import { Button, Empty, Loading, Seg } from "../ui/parts";

export function RunsPage() {
  useTick(30_000);
  const { data } = useCore<RunRow[]>("runs.list", { limit: 200 }),
    [show, setShow] = useState("all"),
    [repo, setRepo] = useState("");
  const groups: Record<string, string[]> = {
    all: [],
    now: ["running", "queued", "sleeping", "paused"],
    mine: ["waiting"],
    done: ["done"],
    bad: ["failed", "rejected", "stopped"],
  };
  const repos = useMemo(() => [...new Set(data?.map((r) => r.repository).filter(Boolean))], [data]);
  const rows =
    data?.filter((r) => (show === "all" || groups[show].includes(r.status)) && (!repo || r.repository === repo)) ?? [];
  // How often work is sent back, side by side for each repository.
  const quality = useMemo(
    () =>
      repos
        .map((id) => {
          const all = data!.filter((r) => r.repository === id && !r.test && ["done", "rejected"].includes(r.status));
          return { id, n: all.length, back: all.filter((r) => r.changes > 0 || r.status === "rejected").length };
        })
        .filter((x) => x.n >= 3),
    [data, repos],
  );
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1 className="grow">{t("실행", "Runs")}</h1>
        {repos.length > 1 && (
          <select
            aria-label={t("레포지토리", "Repository")}
            style={{ width: 200 }}
            value={repo}
            onChange={(e) => setRepo(e.target.value)}
          >
            <option value="">{t("모든 레포지토리", "Every repository")}</option>
            {repos.map((r) => (
              <option key={r}>{r}</option>
            ))}
          </select>
        )}
      </div>
      {!data ? (
        <Loading />
      ) : !data.length ? (
        <Empty title={t("아직 실행이 없습니다", "No runs yet")}>
          <Button kind="pri" onClick={() => go("start")}>
            {t("새 업무 시작", "Start work")}
          </Button>
        </Empty>
      ) : (
        <div className="body scroll" style={{ display: "flex", flexDirection: "column", gap: 18, paddingTop: 18 }}>
          {quality.length > 1 && (
            <section
              className="card"
              style={{ padding: "14px 18px", display: "flex", flexDirection: "column", gap: 8 }}
            >
              <h3 className="h3">{t("사람이 되돌린 비율", "How often people sent work back")}</h3>
              {quality.map((q) => (
                <div key={q.id} className="row">
                  <span className="cut" style={{ width: 170 }}>
                    {q.id}
                  </span>
                  <span
                    className="grow"
                    style={{ height: 8, borderRadius: 4, background: "var(--track)", overflow: "hidden" }}
                  >
                    <span
                      style={{
                        display: "block",
                        height: "100%",
                        width: `${(q.back / q.n) * 100}%`,
                        background: "var(--amber)",
                      }}
                    />
                  </span>
                  <span className="sub" style={{ width: 110, textAlign: "right" }}>
                    {Math.round((q.back / q.n) * 100)}% ({q.back}/{q.n})
                  </span>
                </div>
              ))}
            </section>
          )}
          <div>
            <Seg
              label={t("상태", "Status")}
              value={show}
              onChange={setShow}
              options={[
                ["all", t("전체", "All")],
                ["now", t("일하는 중", "Working")],
                ["mine", t("내 차례", "Your turn")],
                ["done", t("완료", "Done")],
                ["bad", t("끝나지 못함", "Not finished")],
              ]}
            />
          </div>
          <table className="table">
            <thead>
              <tr>
                <th>{t("업무", "Work")}</th>
                <th>{t("레포지토리", "Repository")}</th>
                <th style={{ width: 210 }}>{t("진행", "Progress")}</th>
                <th>{t("상태", "Status")}</th>
                <th className="num">{t("고친 횟수", "Changes")}</th>
                <th className="num">{t("걸린 시간", "Time")}</th>
                <th className="num">{t("비용", "Cost")}</th>
                <th className="num">{t("시작", "Started")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const now =
                  r.steps.find((s) => s.id === r.wait?.step) ??
                  r.steps.find((s) => s.status === "running" || s.status === "sleeping");
                return (
                  <tr
                    key={r.id}
                    tabIndex={0}
                    onClick={() => go("runs", r.id)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") go("runs", r.id);
                    }}
                  >
                    <td style={{ maxWidth: 340 }}>
                      <b className="cut" style={{ display: "block", fontWeight: 600 }}>
                        {r.title}
                      </b>
                      <span className="sub">
                        {r.name}
                        {r.test ? t(", 시험 실행", ", test run") : ""}
                      </span>
                    </td>
                    <td className="cut">{r.repository}</td>
                    <td>
                      <span className="steps-line">
                        {r.steps.map((s) => (
                          <i
                            key={s.id}
                            className={
                              s.id === r.wait?.step
                                ? "human"
                                : s.status === "done"
                                  ? "done"
                                  : s.status === "running" || s.status === "sleeping"
                                    ? "now"
                                    : s.status === "failed" || s.status === "unclear"
                                      ? "bad"
                                      : s.status === "skipped"
                                        ? "skipped"
                                        : ""
                            }
                          />
                        ))}
                      </span>
                      {now && (
                        <span className="sub cut" style={{ display: "block", marginTop: 3 }}>
                          {now.name || now.id}
                        </span>
                      )}
                    </td>
                    <td>
                      <span className={`chip ${statusKind(r.status)}`}>{statusWord(r.status)}</span>
                    </td>
                    <td className="num">{r.changes}</td>
                    <td className="num">{span(r.created_at, r.ended_at)}</td>
                    <td className="num">{money(r.cost_usd)}</td>
                    <td className="num sub">{ago(r.created_at)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {!rows.length && (
            <p className="sub" style={{ padding: 12 }}>
              {t("해당하는 실행이 없습니다.", "Nothing matches.")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}
