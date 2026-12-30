import { useDeferredValue, useRef } from "react";
import { go, useCore, useKept, useTick } from "../lib/core";
import { isOver, rowSteps } from "../lib/standing";
import { together } from "../lib/places";
import type { RunRow, Tally } from "../lib/types";
import { ago, money, span, statusKind, statusWord, t } from "../lib/words";
import { Button, Empty, Loading, Seg } from "../ui/parts";
import { StepsLine } from "../ui/Progress";

interface Stats {
  days: number;
  all: Tally;
  versions: Tally[];
  by_repository: Tally[];
  pipelines: { id: string; name: string }[];
  repositories: { id: string }[];
  /** Whether the pipeline is still there. Its runs stay either way. */
  exists: boolean;
}
const STEP = 50;
const GROUPS: Record<string, string[]> = {
  all: [],
  now: ["running", "queued", "sleeping", "paused"],
  mine: ["waiting"],
  done: ["done"],
  bad: ["failed", "rejected", "stopped"],
};
const part = (n: number, of: number) => (of ? `${Math.round((n / of) * 100)}%` : t("아직 없음", "none yet"));
const minutes = (m: number | null) =>
  m === null ? t("아직 없음", "none yet") : span(new Date(Date.now() - m * 60_000).toISOString());

/** Every run, or the history of one pipeline. */
export function RunsPage({ pipeline }: { pipeline?: string }) {
  useTick(30_000);
  // Kept, so that coming back from a run finds the list as it was left.
  const own = `runs ${pipeline ?? ""}`,
    [show, setShow] = useKept(`${own} status`, "all"),
    [repository, setRepository] = useKept(`${own} repository`, ""),
    [find, setFind] = useKept(`${own} find`, ""),
    [limit, setLimit] = useKept(`${own} limit`, STEP),
    words = useDeferredValue(find.trim());
  const { data: found } = useCore<RunRow[]>("runs.list", {
      pipeline,
      repository: repository || undefined,
      status: GROUPS[show],
      find: words || undefined,
      limit,
    }),
    { data: stats } = useCore<Stats>("runs.stats", { pipeline });
  // The list stays while the next one is on its way, or every letter typed would empty the page.
  const before = useRef(found);
  if (found) before.current = found;
  const data = found ?? before.current;
  // One that has not run yet is only known to the list of pipelines.
  const { data: every } = useCore<{ id: string; name?: string }[]>(pipeline ? "pipelines.list" : null),
    known = (list?: { id: string; name?: string }[]) => list?.find((p) => p.id === pipeline)?.name;
  const name = known(stats?.pipelines) ?? known(every) ?? pipeline,
    all = stats?.all,
    filtered = show !== "all" || !!repository || !!words;
  const again = (fn: () => void) => {
    setLimit(STEP);
    fn();
  };
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        {pipeline && (
          <Button kind="ghost" icon="undo" name={t("모든 실행으로", "Back to every run")} onClick={() => go("runs")} />
        )}
        <h1 className="grow cut">{pipeline ? t(`${name} 이력`, `History of ${name}`) : t("실행", "Runs")}</h1>
        {pipeline && stats?.exists && (
          <Button kind="ghost" icon="flow" onClick={() => go("pipelines", pipeline)}>
            {t("파이프라인 보기", "See the pipeline")}
          </Button>
        )}
        {!!stats && stats.pipelines.length > 0 && (
          <select
            aria-label={t("파이프라인", "Pipeline")}
            style={{ width: 190 }}
            value={pipeline ?? ""}
            onChange={(e) => (e.target.value ? go("history", e.target.value) : go("runs"))}
          >
            <option value="">{t("모든 파이프라인", "Every pipeline")}</option>
            {stats.pipelines.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name ?? p.id}
              </option>
            ))}
          </select>
        )}
        {!pipeline && !!stats && stats.repositories.length > 1 && (
          <select
            aria-label={t("레포지토리", "Repository")}
            style={{ width: 180 }}
            value={repository}
            onChange={(e) => again(() => setRepository(e.target.value))}
          >
            <option value="">{t("모든 레포지토리", "Every repository")}</option>
            {stats.repositories.map((r) => (
              <option key={r.id}>{r.id}</option>
            ))}
          </select>
        )}
      </div>
      {!data ? (
        <Loading />
      ) : !data.length && !filtered ? (
        <Empty title={t("아직 실행이 없습니다", "No runs yet")}>
          <Button kind="pri" onClick={() => go("start", ...(pipeline ? [pipeline] : []))}>
            {t("새 업무 시작", "Start work")}
          </Button>
        </Empty>
      ) : (
        <div className="body scroll" style={{ display: "flex", flexDirection: "column", gap: 18, paddingTop: 18 }}>
          {pipeline && !!all?.runs && (
            <div className="facts">
              {(
                [
                  [
                    t(`최근 ${stats!.days}일`, `Last ${stats!.days} days`),
                    t(`${all.runs}건`, `${all.runs} run${all.runs > 1 ? "s" : ""}`),
                    true,
                  ],
                  [t("끝까지 간 비율", "Completion rate"), part(all.done, all.done + all.bad), all.done + all.bad],
                  [t("사람이 되돌린 비율", "Sent back by people"), part(all.back, all.judged), all.judged],
                  [t("보통 걸린 시간", "Typical time"), minutes(all.minutes), all.minutes !== null],
                  [t("평균 비용", "Average cost"), money(all.cost_usd), all.done],
                ] as [string, string, unknown][]
              )
                // What there is no number for yet says nothing.
                .filter((x) => x[2])
                .map(([k, x]) => (
                  <span key={k}>
                    <span className="sub">{k}</span> <b>{x}</b>
                  </span>
                ))}
            </div>
          )}
          {pipeline && !!stats && stats.versions.length > 1 && <Versions list={stats.versions} />}
          {!pipeline && !!stats && <SentBack list={stats.by_repository.filter((r) => r.judged >= 3)} />}
          <div className="row">
            <Seg
              label={t("상태", "Status")}
              value={show}
              onChange={(s) => again(() => setShow(s))}
              options={[
                ["all", t("전체", "All")],
                ["now", t("일하는 중", "Working")],
                ["mine", t("내 차례", "Your turn")],
                ["done", t("완료", "Done")],
                ["bad", t("끝나지 못함", "Not finished")],
              ]}
            />
            <span className="grow" />
            <input
              type="search"
              style={{ width: 220 }}
              value={find}
              placeholder={t("업무 이름이나 번호로 찾기", "Find by name or number")}
              aria-label={t("업무 이름이나 번호로 찾기", "Find by name or number")}
              onChange={(e) => again(() => setFind(e.target.value))}
            />
          </div>
          <table className="table">
            <thead>
              <tr>
                <th>{t("업무", "Work")}</th>
                <th>{pipeline ? t("버전", "Version") : t("레포지토리", "Repository")}</th>
                <th style={{ width: 210 }}>{t("진행", "Progress")}</th>
                <th>{t("상태", "Status")}</th>
                <th className="num">{t("고친 횟수", "Changes")}</th>
                <th className="num">{t("걸린 시간", "Time")}</th>
                <th className="num">{t("비용", "Cost")}</th>
                <th className="num">{t("시작", "Started")}</th>
              </tr>
            </thead>
            <tbody>
              {data.map((r) => (
                <Row
                  key={r.id}
                  r={r}
                  own={!!pipeline}
                  open={() => {
                    // Also after the window was closed and opened again.
                    localStorage.setItem("weir-back", pipeline ?? "");
                    go("runs", r.id);
                  }}
                />
              ))}
            </tbody>
          </table>
          {!data.length && (
            <p className="sub" style={{ padding: 12 }}>
              {t("해당하는 실행이 없습니다.", "Nothing matches.")}
            </p>
          )}
          {data.length === limit && limit < 1000 && (
            <div style={{ textAlign: "center" }}>
              <Button onClick={() => setLimit(limit + STEP)}>{t("이전 실행 더 보기", "Show earlier runs")}</Button>
            </div>
          )}
          {data.length >= 1000 && (
            <p className="sub" style={{ textAlign: "center" }}>
              {t("더 오래된 실행은 이름이나 번호로 찾으세요.", "Find older runs by their name or number.")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

function Row({ r, own, open }: { r: RunRow; own: boolean; open: () => void }) {
  const steps = rowSteps(r),
    now = steps.find((s) => !isOver(s.state) && !["skipped", "later"].includes(s.state));
  return (
    <tr
      tabIndex={0}
      onClick={open}
      onKeyDown={(e) => {
        if (e.key === "Enter") open();
      }}
    >
      <td style={{ maxWidth: 340 }}>
        <b className="cut" style={{ display: "block", fontWeight: 600 }}>
          {r.title}
        </b>
        <span className="sub">
          {own ? `#${r.id}` : r.name}
          {r.test ? t(", 시험 실행", ", test run") : ""}
        </span>
      </td>
      <td className="cut" title={r.along?.length ? [r.repository, ...r.along].join(", ") : undefined}>
        {own ? (r.number ? `v${r.number}` : t("시험", "test")) : together(r.repository, r.along)}
      </td>
      <td>
        <StepsLine steps={steps} />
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
}

/** Whether a new version of the pipeline works better than the one before. */
function Versions({ list }: { list: Tally[] }) {
  return (
    <section className="card" style={{ padding: "14px 18px 8px" }}>
      <h3 className="h3">{t("버전별 비교", "Version by version")}</h3>
      <table className="table still">
        <thead>
          <tr>
            <th>{t("버전", "Version")}</th>
            <th className="num">{t("실행", "Runs")}</th>
            <th className="num">{t("끝까지 간 비율", "Completion rate")}</th>
            <th className="num">{t("사람이 되돌린 비율", "Sent back by people")}</th>
            <th className="num">{t("보통 걸린 시간", "Typical time")}</th>
            <th className="num">{t("평균 비용", "Average cost")}</th>
          </tr>
        </thead>
        <tbody>
          {[...list]
            .reverse()
            .slice(0, 5)
            .map((v) => (
              <tr key={v.id}>
                <td>v{v.id}</td>
                <td className="num">{v.runs}</td>
                <td className="num">{part(v.done, v.done + v.bad)}</td>
                <td className="num">{part(v.back, v.judged)}</td>
                <td className="num">{minutes(v.minutes)}</td>
                <td className="num">{v.done ? money(v.cost_usd) : t("아직 없음", "none yet")}</td>
              </tr>
            ))}
        </tbody>
      </table>
    </section>
  );
}

/** How often work is sent back, side by side for each repository. */
function SentBack({ list }: { list: Tally[] }) {
  if (list.length < 2) return null;
  return (
    <section className="card" style={{ padding: "14px 18px", display: "flex", flexDirection: "column", gap: 8 }}>
      <h3 className="h3">{t("사람이 되돌린 비율", "How often people sent work back")}</h3>
      {list.map((q) => (
        <div key={q.id} className="row">
          <span className="cut" style={{ width: 170 }}>
            {q.id}
          </span>
          <span className="grow" style={{ height: 8, borderRadius: 4, background: "var(--track)", overflow: "hidden" }}>
            <span
              style={{
                display: "block",
                height: "100%",
                width: `${(q.back / q.judged) * 100}%`,
                background: "var(--amber)",
              }}
            />
          </span>
          <span className="sub" style={{ width: 110, textAlign: "right" }}>
            {Math.round((q.back / q.judged) * 100)}% ({q.back}/{q.judged})
          </span>
        </div>
      ))}
    </section>
  );
}
