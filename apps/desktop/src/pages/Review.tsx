import { Fragment, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { call, go, refresh, useAction, useCore, useKept, useTick } from "../lib/core";
import { isOver, stepStatus, tellAboutCode, waitWord } from "../lib/standing";
import type { Artifact, Json, RunView, Wait } from "../lib/types";
import { said } from "../lib/said";
import { namesOf, partsOf, placeOf, repositoryAt, together } from "../lib/places";
import { ago, particle, t } from "../lib/words";
import { Changes } from "../ui/Changes";
import { Icon } from "../ui/icons";
import { PipelineMap } from "../ui/Map";
import { Button, Dialog, Diff, Empty, Labelled, Loading, Markdown, Menu, Path, Tabs } from "../ui/parts";
import { Outcome } from "../ui/Outcome";
import { useRunMap } from "../ui/runMap";
import { Again, Need, StopRun } from "./Dialogs";
import { AsRule } from "./Rule";
import { Talk } from "./Talk";

/** One request to a person. What to decide comes first, the talk with the agent stands beside it. */
export function ReviewPage({ id }: { id: number }) {
  const { data: waits } = useCore<Wait[]>("waits.list");
  const mine = waits?.find((w) => w.id === id);
  const run = useRef<number | null>(null);
  if (mine) run.current = mine.run_id;
  const { data } = useCore<RunView>(run.current ? "runs.get" : null, { id: run.current });
  if (!waits || (run.current && !data))
    return (
      <div className="sheet">
        <Loading />
      </div>
    );
  if (!data)
    return (
      <div className="sheet">
        <Empty title={t("이미 끝난 일입니다", "This is already settled")}>
          <Button kind="pri" onClick={() => go("inbox")}>
            {t("내 할 일로", "Back to your list")}
          </Button>
        </Empty>
      </div>
    );
  const wait = data.wait;
  // The same run may come back with a newer request, for example after a change was checked again.
  if (!wait) return <After view={data} next={waits.find((w) => w.run_id !== run.current)} />;
  return wait.kind === "approval" ? (
    <Approval key={wait.id} view={data} wait={wait} />
  ) : (
    <Other key={wait.id} view={data} wait={wait} />
  );
}

/** Between two decisions: what is happening now, on the map. */
function After({ view, next }: { view: RunView; next?: Wait }) {
  const r = view.run,
    { steps, triggers, crew, status, marks } = useRunMap(view);
  const now = steps.find((s) => ["running", "sleeping"].includes(status[s.id]));
  const working = ["running", "queued", "sleeping"].includes(r.status);
  const title = working
    ? now
      ? t(`${now.name || now.id} 하는 중`, `Working on: ${now.name || now.id}`)
      : t("이어서 진행합니다", "Going on")
    : r.status === "rejected"
      ? t("반려했습니다", "Rejected")
      : t("정리했습니다", "Settled");
  return (
    <div className="sheet">
      <Head view={view}>
        {next ? (
          <Button kind="pri" onClick={() => go("inbox", next.id)}>
            {t("다음 할 일", "Next one")}
          </Button>
        ) : (
          <Button onClick={() => go("inbox")}>{t("내 할 일로", "Back to your list")}</Button>
        )}
      </Head>
      {r.status === "done" ? (
        <div className="ended">
          <Outcome v={view} onCode={() => go("runs", r.id)} />
        </div>
      ) : (
        <div className="row" role="status" style={{ padding: "14px 20px", borderBottom: "1px solid var(--line)" }}>
          {working && <span className="spin" style={{ color: "var(--blue-ink)" }} />}
          <b style={{ fontWeight: 600 }}>{title}</b>
          <span className="sub grow cut">
            {working
              ? t(
                  "다시 결정할 것이 생기면 이 화면이 바뀝니다. 다른 일을 보셔도 됩니다.",
                  "This page changes when there is something to decide again. You can leave it.",
                )
              : said(r.error ?? "")}
          </span>
          <button type="button" className="link" onClick={() => go("runs", r.id)}>
            {t("진행 보기", "See the run")}
          </button>
        </div>
      )}
      <PipelineMap
        steps={steps}
        triggers={triggers}
        crew={crew}
        status={status}
        marks={marks}
        onSelect={(s, a) => go("runs", r.id, s, ...(a ? [a] : []))}
      />
    </div>
  );
}

function Head({ view, children, sub }: { view: RunView; children?: ReactNode; sub?: ReactNode }) {
  const steps = view.pipeline.steps,
    at = steps.findIndex((s) => s.id === view.wait?.step);
  return (
    <div data-tauri-drag-region className="bar">
      <Button kind="ghost" icon="undo" name={t("내 할 일로", "Back to your list")} onClick={() => go("inbox")} />
      <div className="grow" style={{ minWidth: 180 }}>
        <h1 className="cut">{view.run.title}</h1>
        <div className="sub cut">
          {sub ?? [together(view.repository?.name, namesOf(view)), view.pipeline.name].filter(Boolean).join(", ")}
        </div>
      </div>
      <button
        type="button"
        className="row"
        title={t("진행 보기", "See the run")}
        onClick={() => go("runs", view.run.id)}
      >
        <span className="steps-line" style={{ width: Math.min(220, steps.length * 18) }}>
          {steps.map((s) => {
            const x = stepStatus(view, s);
            return (
              <i
                key={s.id}
                className={
                  isOver(x)
                    ? x === "open"
                      ? "human"
                      : "done"
                    : x === "waiting"
                      ? "human"
                      : x === "running" || x === "sleeping"
                        ? "now"
                        : x === "failed" || x === "unclear"
                          ? "bad"
                          : x === "skipped"
                            ? "skipped"
                            : ""
                }
              />
            );
          })}
        </span>
        {at >= 0 && (
          <span className="sub">
            {at + 1}/{steps.length}
          </span>
        )}
      </button>
      {children}
    </div>
  );
}

function Approval({ view, wait }: { view: RunView; wait: Wait }) {
  const p = wait.payload,
    step = view.pipeline.steps.find((s) => s.id === wait.step)!,
    r = view.run;
  const arts = p.artifacts
    .map((a: Json) => view.artifacts.find((x) => x.step === a.step && x.version === a.version))
    .filter(Boolean) as RunView["artifacts"];
  const nameOf = (id: string) => view.pipeline.steps.find((s) => s.id === id)?.name || id;
  // The document people talk about comes first, reviews of it go into one tab.
  const reviews = arts.filter((a) => a.data.verdict !== "none" || a.data.reviews),
    docs = arts.filter((a) => !reviews.includes(a));
  const main = docs.find((a) => a.step === p.chat_with) ?? docs[docs.length - 1] ?? arts[0];
  const code = !!(view.change?.actual && view.change.files.length);
  const [tab, setTab] = useState<string>(main?.step ?? "code"),
    [picked, setPicked] = useKept<Record<string, Json>>(`choices ${wait.id}`, {}),
    [viewed, setViewed] = useKept<string[]>(`seen ${wait.id}`, []),
    [dialog, setDialog] = useState<"" | "reject" | "again">(""),
    [quote, setQuote] = useState(""),
    [at, setAt] = useState("");
  const [busy, run] = useAction(),
    { data: changed } = useCore<Json[]>(code ? "runs.diff" : null, { id: r.id, sha: view.change?.lines });
  const chosen = (d: Json) => {
    const c = picked[d.key];
    return typeof c === "string" ? !!c : !!c?.text?.trim();
  };
  const open = p.decisions.filter((d: Json) => !chosen(d)).length,
    unseen = p.must_view.filter((m: Json) => !viewed.includes(m.path));
  const approved = wait.status === "approved",
    answering = view.messages.some((m) => m.status === "pending" && m.step === p.chat_with);
  const decide = (decision: Json) =>
    run(async () => {
      tellAboutCode(await call("waits.decide", { id: wait.id, decision }));
      setDialog("");
      refresh("waits.", "runs.", "overview");
    });
  const approve = () =>
    decide({ action: "approve", choices: picked, viewed, versions: p.artifacts.map((a: Json) => [a.step, a.version]) });
  // What is merged before the repository whose checks have not passed.
  const before = partsOf(view)
    .filter((x) => x.url && !p.later?.some((o: Json) => o.name === x.name))
    .map((x) => x.name)
    .join(", ");
  const label = answering
    ? t("답을 기다리는 중", "Waiting for the answer")
    : open
      ? t(`고를 것 ${open}개 남음`, `${open} left to choose`)
      : unseen.length
        ? t(
            `꼭 볼 파일 ${unseen.length}개 남음`,
            `${unseen.length} file${unseen.length > 1 ? "s" : ""} left to look at`,
          )
        : p.later?.length
          ? t(`승인하고 ${before}부터 병합`, `Approve and merge ${before} first`)
          : p.next
            ? t("승인", "Approve")
            : t("승인하고 마치기", "Approve and finish");
  /** Goes to the next thing that keeps this from being approved. */
  const missing = () => {
    if (!open) return setTab("code");
    setTab(main?.step ?? tab);
    const key = p.decisions.find((d: Json) => !chosen(d))?.key;
    setTimeout(() => {
      const box = document.querySelector<HTMLElement>(`[data-choice="${CSS.escape(key)}"]`);
      box?.scrollIntoView({ block: "center", behavior: "smooth" });
      const empty = box?.querySelector<HTMLElement>("input[type=text]") ?? box?.querySelector<HTMLElement>("input");
      empty?.focus({ preventScroll: true });
    });
  };
  const ready = !answering && !open && !unseen.length,
    // With the documents that steps have saved, as the list beside the code shows them.
    total = changed?.length ?? view.change?.files.length;
  const tabs: [string, string][] = [
    ...(main ? [[main.step, docs.length ? nameOf(main.step) : t("내용", "Contents")] as [string, string]] : []),
    ...(code ? [["code", t(`바뀐 코드 ${total}`, `Code ${total}`)] as [string, string]] : []),
    ...docs.filter((a) => a !== main).map((a) => [a.step, nameOf(a.step)] as [string, string]),
    ...(reviews.length && !(reviews.length === 1 && reviews[0] === main)
      ? [
          [
            "reviews",
            t(
              `리뷰 ${reviews.reduce((n, a) => n + (a.data.reviews?.length ?? 1), 0)}`,
              `Reviews ${reviews.reduce((n, a) => n + (a.data.reviews?.length ?? 1), 0)}`,
            ),
          ] as [string, string],
        ]
      : []),
    ...(main && main.version > 1 ? [["versions", t("바뀐 점", "What changed")] as [string, string]] : []),
  ];
  const shown = arts.find((a) => a.step === tab);
  return (
    <div className="grow" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
      <div className="sheet" style={{ flex: "none" }}>
        <Head
          view={view}
          sub={
            <>
              {step.name || step.id}
              {wait.due_at && (
                <>
                  ,{" "}
                  <span style={{ color: Date.parse(wait.due_at) < Date.now() + 3.6e6 ? "var(--red-ink)" : undefined }}>
                    {ago(wait.due_at)}
                  </span>
                </>
              )}
              {r.test ? t(", 시험 실행", ", test run") : ""}
            </>
          }
        >
          {approved ? (
            <Undo wait={wait} />
          ) : (
            <>
              <Button kind="ghost" icon="redo" onClick={() => setDialog("again")}>
                {t("앞 스텝으로", "Go back")}
              </Button>
              <Button kind="ghost" onClick={() => setDialog("reject")}>
                {t("반려", "Reject")}
              </Button>
              <Button
                kind={ready ? "go" : undefined}
                icon={ready ? "check" : undefined}
                busy={busy}
                disabled={answering}
                aria-disabled={!ready}
                onClick={ready ? approve : missing}
              >
                {label}
              </Button>
            </>
          )}
        </Head>
      </div>
      <div style={{ flex: 1, minHeight: 0, display: "flex", gap: 8 }}>
        <div className="sheet" style={{ flex: "1.75 1 0" }}>
          <div data-tauri-drag-region className="bar" style={{ minHeight: 46, padding: "6px 14px" }}>
            <Tabs value={tab} options={tabs} onChange={setTab} />
            <span className="grow" />
            {main && (
              <span className={`chip ${main.by !== "agent" ? "ok" : ""}`}>
                v{main.version}
                {main.by !== "agent" ? t(", 채팅으로 고침", ", changed by chat") : ""}
              </span>
            )}
          </div>
          {p.later?.map((o: Json) => (
            <div key={o.name} className="note wait not-yet">
              <b>{t(`${o.name}의 검사가 아직 통과하지 못했습니다`, `The checks of ${o.name} have not passed yet`)}</b>
              <p>
                {t(
                  `${before}의 변경이 병합돼야 통과하는 것일 수 있습니다. 승인하면 ${before}부터 바로 병합하고, ${o.name}의 병합은 검사가 통과할 때까지 기다립니다. 실제 문제라면 앞 스텝으로 돌려보내세요.`,
                  `They may pass only once the change in ${before} is merged. If you approve, ${before} is merged at once, and ${o.name} after its checks pass. If the failure is real, send it back.`,
                )}
              </p>
              <details className="more">
                <summary>{t("무엇이 실패했나", "What failed")}</summary>
                <Markdown text={said(o.said ?? "")} />
              </details>
            </div>
          ))}
          {tab === "code" ? (
            <CodeView
              key={at}
              start={at}
              v={view}
              must={p.must_view}
              viewed={viewed}
              onView={(f) => setViewed((seen) => (seen.includes(f) ? seen : [...seen, f]))}
              total={view.change}
            />
          ) : (
            <div className="body scroll">
              <div style={{ maxWidth: 720, margin: "0 auto", display: "flex", flexDirection: "column", gap: 22 }}>
                {tab === "reviews" ? (
                  reviews.map((a) => (
                    <Reviews
                      run={view}
                      key={a.step}
                      a={a.data}
                      name={nameOf(a.step)}
                      onFile={
                        code
                          ? (f) => {
                              setAt(f);
                              setTab("code");
                            }
                          : undefined
                      }
                    />
                  ))
                ) : tab === "versions" ? (
                  <Versions view={view} step={main!.step} />
                ) : shown ? (
                  <>
                    {shown === main && (
                      <p style={{ color: "var(--ink2)" }}>
                        <b style={{ color: "var(--ink3)", fontWeight: 600, marginRight: 8 }}>{t("요청", "Request")}</b>
                        {String(r.inputs?.request ?? r.title).split("\n")[0]}
                        {typeof r.inputs?.link === "string" && <span className="sub mono"> {r.inputs.link}</span>}
                      </p>
                    )}
                    <Document
                      a={shown.data}
                      before={
                        view.artifacts.find((x) => x.step === shown.step && x.version === shown.version - 1)?.data
                      }
                      onPick={p.chat_with ? setQuote : undefined}
                    >
                      {shown === main && partsOf(view).length > 0 && (
                        <section className="sect">
                          <h3>{t("PR (병합 순서)", "Pull requests (merge order)")}</h3>
                          <Changes v={view} />
                        </section>
                      )}
                      {shown === main &&
                        p.overruled?.map((o: Json) => (
                          <details key={o.step} className="note wait">
                            <summary style={{ cursor: "pointer" }}>
                              {t(`넘긴 리뷰: ${o.name}. 이유: `, `Overruled: ${o.name}. Why: `)}
                              {o.reason}
                            </summary>
                            <Markdown text={said(o.said ?? "")} />
                          </details>
                        ))}
                      {shown === main && p.decisions.length > 0 && (
                        <Decisions list={p.decisions} value={picked} onChange={approved ? () => {} : setPicked} />
                      )}
                      {shown === main && unseen.length > 0 && (
                        <div className="note wait row">
                          <Icon name="eye" size={16} />
                          <span className="grow">
                            {t("승인하기 전에 꼭 볼 파일이 있습니다: ", "Look at these before you approve: ")}
                            {unseen.map((m: Json, i: number) => (
                              <Fragment key={m.path}>
                                {i > 0 && ", "}
                                <Path of={m.path} />
                              </Fragment>
                            ))}
                          </span>
                          <Button small onClick={() => setTab("code")}>
                            {t("보기", "Look")}
                          </Button>
                        </div>
                      )}
                    </Document>
                  </>
                ) : (
                  <p className="sub">{t("보여 줄 문서가 없습니다.", "There is no document to show.")}</p>
                )}
              </div>
            </div>
          )}
        </div>
        {p.chat_with && (
          <aside className="sheet" style={{ flex: "1 1 0", minWidth: 300 }}>
            <Talk
              view={view}
              step={p.chat_with}
              agent={view.pipeline.steps.find((s) => s.id === p.chat_with)!.agents![0].use}
              quote={quote}
              clear={() => setQuote("")}
              locked={approved}
            />
          </aside>
        )}
      </div>
      {dialog === "reject" && (
        <Reject busy={busy} onClose={() => setDialog("")} onDone={(reason) => decide({ action: "reject", reason })} />
      )}
      {dialog === "again" && (
        <Again
          view={view}
          until={wait.step}
          busy={busy}
          onClose={() => setDialog("")}
          onDone={(s, note, how) => decide({ action: "restart", step: s, note, how })}
        />
      )}
    </div>
  );
}

function Undo({ wait }: { wait: Wait }) {
  useTick(500);
  // These buttons appear where "Approve" was. The second half of a double click must not press them.
  const [early, setEarly] = useState(true);
  useEffect(() => {
    const timer = setTimeout(() => setEarly(false), 900);
    return () => clearTimeout(timer);
  }, []);
  const [busy, run] = useAction(),
    left = Math.max(0, Math.ceil((Date.parse(wait.effective_at!) - Date.now()) / 1000));
  const act = (m: string) =>
    run(async () => {
      await call(m, { id: wait.id });
      refresh("waits.", "runs.", "overview");
    });
  return (
    <>
      <span className="chip ok">
        <Icon name="check" size={13} width={2.5} />
        {t(`승인함, ${left}초 뒤 진행`, `Approved, goes on in ${left} s`)}
      </span>
      <Button busy={busy} disabled={early} onClick={() => act("waits.undo")}>
        {t("승인 취소", "Take it back")}
      </Button>
      <Button kind="ghost" busy={busy} disabled={early} onClick={() => act("waits.now")}>
        {t("바로 시작", "Go now")}
      </Button>
    </>
  );
}

export function Document({
  a,
  before,
  children,
  onPick,
}: {
  a: Artifact;
  before?: Artifact;
  children?: ReactNode;
  onPick?: (q: string) => void;
}) {
  const fresh = useMemo(
    () => (before ? a.body.split("\n").filter((l) => l.trim() && !before.body.includes(l)) : []),
    [a, before],
  );
  const risks = a.risks ?? [],
    files = a.files ?? [],
    checks = a.checks ?? [];
  return (
    <>
      <div className="col" style={{ gap: 8 }}>
        <h2 style={{ fontSize: 23, lineHeight: 1.35, fontWeight: 650, letterSpacing: "-.01em" }}>{a.title}</h2>
        {a.conclusion && <p style={{ fontSize: 15.5, lineHeight: 1.65, color: "var(--ink)" }}>{a.conclusion}</p>}
      </div>
      {children}
      {a.body && <Markdown text={a.body} fresh={fresh} onPick={onPick} />}
      {risks.length > 0 && (
        <section className="sect">
          <h3>{t("남은 위험", "Remaining risks")}</h3>
          {risks.map((r, i) => (
            <div key={i} className="row" style={{ alignItems: "flex-start" }}>
              <span style={{ color: r.level === "high" ? "var(--red-ink)" : "var(--amber-ink)", marginTop: 3 }}>
                <Icon name="alert" size={16} />
              </span>
              <span className="grow">
                {r.level === "high" && <b style={{ fontWeight: 600 }}>{t("큰 위험: ", "Serious: ")}</b>}
                {r.text}
                {r.by && <span className="sub"> {r.by}</span>}
              </span>
            </div>
          ))}
        </section>
      )}
      {checks.length > 0 && (
        <section className="sect">
          <h3>{t("에이전트가 확인했다고 한 것", "What the agent says it checked")}</h3>
          {checks.map((c, i) => (
            <div key={i} className="row">
              <span style={{ color: c.ok ? "var(--green-ink)" : "var(--red-ink)" }}>
                <Icon name={c.ok ? "check" : "x"} size={15} width={2.25} />
              </span>
              <span className="grow">{c.text}</span>
              <span className="sub mono cut" style={{ maxWidth: 220 }}>
                {c.evidence}
              </span>
            </div>
          ))}
        </section>
      )}
      {files.length > 0 && (
        <section className="sect">
          <h3>{t(`파일 ${files.length}개`, `${files.length} file${files.length > 1 ? "s" : ""}`)}</h3>
          <div className="card">
            {files.map((f, i) => (
              <div
                key={f.path}
                className="row"
                style={{ padding: "8px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}
              >
                <span className="cut">
                  <Path of={f.path} />
                </span>
                <span className="sub grow cut">{f.why}</span>
                <span className={`chip ${f.change === "add" ? "ok" : f.change === "delete" ? "bad" : ""}`}>
                  {f.change === "add"
                    ? t("새 파일", "new")
                    : f.change === "delete"
                      ? t("삭제", "deleted")
                      : t("수정", "changed")}
                </span>
              </div>
            ))}
          </div>
        </section>
      )}
    </>
  );
}

function Decisions({
  list,
  value,
  onChange,
}: {
  list: Json[];
  value: Record<string, Json>;
  onChange: (v: Record<string, Json>) => void;
}) {
  return (
    <div className="card" style={{ padding: 18, display: "flex", flexDirection: "column", gap: 20 }}>
      {list.map((d, i) => {
        const own = typeof value[d.key] === "object";
        return (
          <fieldset
            key={d.key}
            data-choice={d.key}
            style={{ border: 0, margin: 0, padding: 0, display: "flex", flexDirection: "column", gap: 10 }}
          >
            <legend style={{ padding: 0, width: "100%", display: "flex", gap: 10, marginBottom: 10 }}>
              <b className="grow" style={{ fontSize: 15, fontWeight: 600 }}>
                {d.question}
              </b>
              <span className="sub">{t(`결정 ${i + 1}/${list.length}`, `Choice ${i + 1}/${list.length}`)}</span>
            </legend>
            {d.why && (
              <p className="sub" style={{ marginTop: -8 }}>
                {d.why}
              </p>
            )}
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(230px, 1fr))", gap: 9 }}>
              {d.options.map((o: Json) => (
                <label key={o.id} className="pick">
                  <input
                    type="radio"
                    name={d.key}
                    checked={value[d.key] === o.id}
                    onChange={() => onChange({ ...value, [d.key]: o.id })}
                  />
                  <span className="grow">
                    <b style={{ fontWeight: 600 }}>{o.label}</b>
                    {o.recommended && (
                      <span className="chip ok" style={{ marginLeft: 8, height: 20 }}>
                        {t("추천", "Suggested")}
                      </span>
                    )}
                    {o.detail && (
                      <span style={{ display: "block", fontSize: 13, color: "var(--ink2)", marginTop: 3 }}>
                        {o.detail}
                      </span>
                    )}
                  </span>
                </label>
              ))}
              <label className="pick" style={{ gridColumn: "1 / -1", padding: "9px 14px" }}>
                <input
                  type="radio"
                  name={d.key}
                  checked={own}
                  onChange={() => onChange({ ...value, [d.key]: { text: "" } })}
                />
                <span className="grow">
                  {t("다르게 하기", "Something else")}
                  {own && (
                    <input
                      type="text"
                      autoFocus
                      style={{ marginTop: 8 }}
                      value={value[d.key].text}
                      placeholder={t("어떻게 할지 적어 주세요", "Say what to do")}
                      aria-invalid={!value[d.key].text.trim()}
                      onChange={(e) => onChange({ ...value, [d.key]: { text: e.target.value } })}
                    />
                  )}
                  {own && !value[d.key].text.trim() && (
                    <small className="missing">
                      {t("어떻게 할지 적어야 승인할 수 있습니다", "Say what to do, then you can approve")}
                    </small>
                  )}
                </span>
              </label>
            </div>
          </fieldset>
        );
      })}
      <p className="sub">
        {t(
          "고른 결정은 승인 기록에 남고, 다음 에이전트가 그대로 따릅니다.",
          "Your choices go on the record, and the next agents have to follow them.",
        )}
      </p>
    </div>
  );
}

export function Reviews({
  a,
  name,
  run,
  onFile,
}: {
  a: Artifact;
  name: string;
  run: RunView;
  onFile?: (path: string) => void;
}) {
  const list = a.reviews ?? [{ agent: name, verdict: a.verdict, conclusion: a.conclusion, findings: a.findings }];
  return (
    <section className="sect" style={{ gap: 12 }}>
      {/* One reviewer says it under its own name. */}
      {(a.reviews || list[0].agent !== name) && <h3 style={{ fontSize: 15 }}>{name}</h3>}
      {list.map((r) => (
        <div key={r.agent} className="card" style={{ padding: 16, display: "flex", flexDirection: "column", gap: 10 }}>
          <div className="row">
            <b className="grow" style={{ fontWeight: 600 }}>
              {r.agent}
            </b>
            <span className={`chip ${r.verdict === "pass" ? "ok" : r.verdict === "fail" ? "bad" : ""}`}>
              {r.verdict === "pass"
                ? t("통과", "Passed")
                : r.verdict === "fail"
                  ? t("고쳐야 함", "Has to change")
                  : t("의견", "Comment")}
            </span>
          </div>
          <p>{r.conclusion}</p>
          {r.findings.map((f: Json, i: number) => (
            <div key={i} className="row" style={{ alignItems: "flex-start", fontSize: 13.5 }}>
              <span className={`chip ${f.severity === "must" ? "bad" : "wait"}`}>
                {f.severity === "must" ? t("꼭 고침", "Must") : t("고치면 좋음", "Should")}
              </span>
              <span className="grow">
                {f.text}
                {f.file && (
                  <button
                    type="button"
                    className="link at-file"
                    disabled={!onFile}
                    title={t("바뀐 코드에서 보기", "See it in the code")}
                    onClick={() => onFile?.(f.file)}
                  >
                    <Path of={`${f.file}${f.line > 0 ? `:${f.line}` : ""}`} />
                  </button>
                )}
              </span>
              <AsRule text={f.text} run={run} repository={repositoryAt(run, placeOf(f.file ?? "").folder)} />
            </div>
          ))}
        </div>
      ))}
    </section>
  );
}

function Versions({ view, step }: { view: RunView; step: string }) {
  const all = view.artifacts.filter((a) => a.step === step),
    [i, setI] = useState(all.length - 1);
  const a = all[i],
    b = all[i - 1],
    A = (a.data.conclusion + "\n" + a.data.body).split("\n"),
    B = b ? (b.data.conclusion + "\n" + b.data.body).split("\n") : [];
  return (
    <>
      <div className="row wrap">
        {all.map(
          (x, j) =>
            j > 0 && (
              <Button key={x.version} small kind={i === j ? "pri" : undefined} onClick={() => setI(j)}>
                v{all[j - 1].version} → v{x.version}
              </Button>
            ),
        )}
        <span className="sub">
          {ago(a.created_at)}
          {a.by !== "agent" ? t(", 채팅으로 고침", ", changed by chat") : ""}
        </span>
      </div>
      <div className="card md" style={{ overflow: "hidden", padding: "6px 0" }}>
        {lineDiff(B, A).map((l, k) =>
          l.s.trim() ? (
            <div
              key={k}
              style={{
                margin: 0,
                padding: "4px 16px",
                background: l.k === "+" ? "var(--green-bg)" : l.k === "-" ? "var(--red-bg)" : undefined,
                color: l.k === "-" ? "var(--red-ink)" : l.k === "+" ? "var(--green-ink)" : "var(--ink2)",
              }}
            >
              {l.k} {l.s}
            </div>
          ) : null,
        )}
      </div>
    </>
  );
}
export function lineDiff(a: string[], b: string[]): { k: " " | "+" | "-"; s: string }[] {
  if (a.length * b.length > 4e6)
    return [...a.map((s) => ({ k: "-" as const, s })), ...b.map((s) => ({ k: "+" as const, s }))];
  const m = Array.from({ length: a.length + 1 }, () => new Uint32Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      m[i][j] = a[i] === b[j] ? m[i + 1][j + 1] + 1 : Math.max(m[i + 1][j], m[i][j + 1]);
  const out: { k: " " | "+" | "-"; s: string }[] = [];
  let i = 0,
    j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      out.push({ k: " ", s: a[i++] });
      j++;
    } else if (i < a.length && (j >= b.length || m[i + 1][j] >= m[i][j + 1])) out.push({ k: "-", s: a[i++] });
    else out.push({ k: "+", s: b[j++] });
  }
  return out;
}

export function CodeView({
  v,
  must = [],
  viewed = [],
  onView,
  total,
  start = "",
}: {
  v: RunView;
  /** The file to begin with. */
  start?: string;
  must?: Json[];
  viewed?: string[];
  onView?: (f: string) => void;
  total?: Json;
}) {
  const run = v.run.id as number,
    { data: files } = useCore<Json[]>("runs.diff", { id: run, sha: total?.lines });
  const [file, setFile] = useState(start);
  // Each repository on its own, and in it what has to be looked at first.
  const groups = useMemo(() => {
    const first = (f: Json) => Number(!must.some((m) => m.path === f.path)),
      of = (folder: string) =>
        (files ?? []).filter((f) => placeOf(f.path).folder === folder).sort((a, b) => first(a) - first(b));
    return ["", ...(v.along ?? []).map((a) => a.folder)]
      .map((folder) => ({ name: repositoryAt(v, folder)?.name ?? folder, files: of(folder) }))
      .filter((g) => g.files.length);
  }, [files, must, v.along]);
  const list = groups.flatMap((g) => g.files),
    several = !!v.along?.length;
  const now = list.some((f) => f.path === file) ? file : (list[0]?.path ?? "");
  const { data } = useCore<Json>(now ? "runs.diff" : null, { id: run, path: now, sha: total?.lines });
  useEffect(() => {
    if (data && now) onView?.(now);
  }, [data, now]);
  if (!files) return <Loading />;
  if (!files.length) return <Empty title={t("바뀐 코드가 없습니다", "No code changed")} />;
  const why: Record<string, string> = {
    protected: t("보호 경로", "Protected"),
    test: t("있던 테스트", "Existing test"),
    checks: t("검사 설정", "Steers the checks"),
  };
  return (
    <div className="split">
      <div
        className="scroll list"
        style={{ width: 250, flex: "none", borderRight: "1px solid var(--line)", padding: 8 }}
      >
        {groups.map((g) => (
          <section key={g.name}>
            {several && (
              <h4 className="of row">
                <span className="grow cut">{g.name}</span>
                <span className="sub">
                  <span style={{ color: "var(--green-ink)" }}>+{g.files.reduce((n, f) => n + f.added, 0)}</span>{" "}
                  <span style={{ color: "var(--red-ink)" }}>-{g.files.reduce((n, f) => n + f.removed, 0)}</span>
                </span>
              </h4>
            )}
            {g.files.map((f) => {
              const m = must.find((x) => x.path === f.path),
                seen = viewed.includes(f.path);
              return (
                <button
                  type="button"
                  key={f.path}
                  className="item"
                  aria-current={f.path === now}
                  style={{ padding: "7px 9px", alignItems: "flex-start" }}
                  onClick={() => setFile(f.path)}
                >
                  <span className="grow">
                    <Path of={f.path} bare />
                    <span className="row" style={{ marginTop: 3, gap: 6 }}>
                      {m && (
                        <span className={`chip ${seen ? "ok" : "wait"}`}>
                          {seen ? t("봤음", "Seen") : (why[m.why] ?? m.why)}
                        </span>
                      )}
                      <span className="sub">
                        <span style={{ color: "var(--green-ink)" }}>+{f.added}</span>{" "}
                        <span style={{ color: "var(--red-ink)" }}>-{f.removed}</span>
                      </span>
                    </span>
                  </span>
                </button>
              );
            })}
          </section>
        ))}
      </div>
      <div className="grow" style={{ display: "flex", flexDirection: "column" }}>
        <div className="row" style={{ padding: "9px 16px", borderBottom: "1px solid var(--line)" }}>
          <span className="cut grow">
            <Path of={now} />
          </span>
        </div>
        <div className="scroll grow" style={{ padding: "8px 0" }}>
          {data ? <Diff text={data.diff} /> : <Loading />}
        </div>
      </div>
    </div>
  );
}

function Reject({ busy, onClose, onDone }: { busy: boolean; onClose: () => void; onDone: (reason: string) => void }) {
  const list = [
      t("요구사항과 다름", "Not what was asked"),
      t("방법이 맞지 않음", "Wrong approach"),
      t("위험이 큼", "Too risky"),
      t("지금 할 일이 아님", "Not now"),
    ],
    [why, setWhy] = useState(""),
    [more, setMore] = useState("");
  return (
    <Dialog title={t("반려하고 끝내기", "Reject and end this run")} onClose={onClose}>
      <p className="sub">
        {t(
          "실행이 여기서 끝납니다. 고쳐서 이어 가려면 채팅으로 말하거나 앞 스텝으로 돌아가세요.",
          "The run ends here. To keep going, talk to the agent or run it again from an earlier step.",
        )}
      </p>
      <div className="col" style={{ gap: 8 }}>
        {list.map((x) => (
          <label key={x} className="pick">
            <input type="radio" name="why" checked={why === x} onChange={() => setWhy(x)} />
            {x}
          </label>
        ))}
      </div>
      <Labelled label={t("덧붙일 말", "Anything to add")}>
        <textarea rows={2} value={more} onChange={(e) => setMore(e.target.value)} />
      </Labelled>
      <div className="row">
        <Button
          busy={busy}
          disabled={!why && !more.trim()}
          className="bad"
          onClick={() => onDone([why, more.trim()].filter(Boolean).join(": "))}
        >
          {t("반려", "Reject")}
        </Button>
        <Button kind="ghost" onClick={onClose}>
          {t("그만두기", "Cancel")}
        </Button>
      </div>
    </Dialog>
  );
}

/** Questions, failures and limits. */
function Other({ view, wait }: { view: RunView; wait: Wait }) {
  const p = wait.payload,
    step = view.pipeline.steps.find((s) => s.id === wait.step)!,
    [icon, , color] = waitWord(wait);
  const [answers, setAnswers] = useState<string[]>([]),
    [note, setNote] = useState(""),
    [usd, setUsd] = useState("5"),
    [again, setAgain] = useState(false),
    [stopping, setStopping] = useState(false),
    [file, setFile] = useState(""),
    [busy, run] = useAction();
  const decide = (decision: Json) =>
    run(async () => {
      tellAboutCode(await call("waits.decide", { id: wait.id, decision }));
      refresh("waits.", "runs.", "overview");
    });
  const name = step.name || step.id,
    // The step whose work was turned down.
    maker = p.broke ? undefined : view.pipeline.steps.find((s) => s.id === step.on_fail?.back_to);
  // What the reviewers said, as long as it is their word and not a breakdown of their own.
  const review = p.broke
      ? undefined
      : view.artifacts.findLast((a) => a.step === step.id && !a.stale && a.data.verdict === "fail")?.data,
    sent = maker && p.tries > 1 ? p.tries - 1 : 0;
  const title = {
    question: t(`${name}: 답이 필요합니다`, `${name} needs an answer`),
    failed: t(`${name}에서 멈췄습니다`, `Stuck at ${name}`),
    unclear: t(
      `${name}${particle(name, "이", "가")} 끝났는지 알 수 없습니다`,
      `It is not clear whether ${name} finished`,
    ),
    limit: t("비용 상한에 닿아 멈췄습니다", "Stopped at the cost limit"),
    approval: "",
  }[wait.kind];
  return (
    <div className="sheet">
      <Head view={view} />
      <div className="body scroll">
        <div style={{ maxWidth: 680, margin: "0 auto", display: "flex", flexDirection: "column", gap: 20 }}>
          <div className="row" style={{ gap: 12 }}>
            <span className="tile" style={{ background: color }}>
              <Icon name={icon} size={18} width={2} />
            </span>
            <div className="grow">
              <h2 style={{ fontSize: 20, fontWeight: 650 }}>{title}</h2>
              {wait.kind === "failed" && sent > 0 && (
                <p className="sub">
                  {t(
                    `자동으로 ${sent}번 돌려보냈지만 다시 통과하지 못했습니다. 이제 정해 주세요.`,
                    `It was sent back ${sent === 1 ? "once" : `${sent} times`} on its own and did not pass. Now it is up to you.`,
                  )}
                </p>
              )}
            </div>
          </div>
          {wait.kind === "question" && (
            <>
              {p.summary && <p style={{ color: "var(--ink2)" }}>{p.summary}</p>}
              {p.questions.map((q: Json, i: number) => (
                <fieldset
                  key={i}
                  className="card"
                  style={{ border: 0, margin: 0, padding: 18, display: "flex", flexDirection: "column", gap: 10 }}
                >
                  <legend className="sr">{q.question}</legend>
                  <b style={{ fontWeight: 600, fontSize: 15 }}>{q.question}</b>
                  {q.options?.length > 0 && (
                    <div className="row wrap">
                      {q.options.map((o: string) => (
                        <Button
                          key={o}
                          kind={answers[i] === o ? "pri" : undefined}
                          onClick={() => setAnswers((a) => Object.assign([...a], { [i]: o }))}
                        >
                          {o}
                        </Button>
                      ))}
                    </div>
                  )}
                  <input
                    type="text"
                    aria-label={q.question}
                    value={answers[i] ?? ""}
                    placeholder={t("직접 적어도 됩니다", "Or write your own")}
                    onChange={(e) => setAnswers((a) => Object.assign([...a], { [i]: e.target.value }))}
                  />
                </fieldset>
              ))}
              <div>
                <Button
                  kind="pri"
                  busy={busy}
                  disabled={p.questions.some((_: Json, i: number) => !answers[i]?.trim())}
                  onClick={() => decide({ action: "answer", answers })}
                >
                  {t("답하고 이어 가기", "Answer and go on")}
                </Button>
              </div>
            </>
          )}
          {wait.kind !== "question" && (
            <>
              {!p.need && review ? (
                <Reviews
                  run={view}
                  a={review}
                  name={view.agents[step.agents?.[0]?.use ?? ""]?.name ?? name}
                  onFile={view.change?.actual ? setFile : undefined}
                />
              ) : (
                !p.need && (
                  <div className="card" style={{ padding: 16 }}>
                    <Markdown
                      text={said(p.message ?? "")
                        .replaceAll("[must]", `**${t("꼭 고침", "Must")}**`)
                        .replaceAll("[should]", `**${t("고치면 좋음", "Should")}**`)}
                    />
                  </div>
                )
              )}
              {p.need ? (
                <Need p={p} busy={busy} onRetry={() => decide({ action: "retry" })} />
              ) : wait.kind === "limit" ? (
                <div className="row wrap" style={{ alignItems: "flex-end" }}>
                  <div style={{ width: 150 }}>
                    <Labelled label={t("더 쓸 수 있는 금액 (USD)", "Allow this much more (USD)")}>
                      <input type="number" min="0" value={usd} onChange={(e) => setUsd(e.target.value)} />
                    </Labelled>
                  </div>
                  <Button
                    kind="pri"
                    busy={busy}
                    disabled={!(Number(usd) > 0)}
                    onClick={() => decide({ action: "retry", add_usd: Number(usd) })}
                  >
                    {t("이어 가기", "Go on")}
                  </Button>
                </div>
              ) : wait.kind === "unclear" ? (
                <>
                  <p style={{ color: "var(--ink2)" }}>
                    {t(
                      "멈춘 순간 밖에 무언가를 보내던 중이었습니다. 두 번 보내지 않도록 기다리고 있습니다. 실제로 됐는지 확인해 주세요.",
                      "It was cut off while it was sending something, and waits so that nothing is sent twice. Please check whether it went through.",
                    )}
                  </p>
                  {p.each && (
                    <p className="sub">
                      {t(
                        "레포지토리마다 차례로 하는 스텝입니다. 다시 하면 이미 끝난 레포지토리는 건너뜁니다.",
                        "This step goes from one repository to the next. Done again, it leaves out those that are finished.",
                      )}
                    </p>
                  )}
                  <div className="row wrap">
                    {!p.each && (
                      <Button kind="pri" busy={busy} onClick={() => decide({ action: "skip" })}>
                        {t("됐습니다, 다음으로", "It went through, go on")}
                      </Button>
                    )}
                    <Button kind={p.each ? "pri" : undefined} busy={busy} onClick={() => decide({ action: "retry" })}>
                      {p.each ? t("다시 하기", "Do it again") : t("안 됐습니다, 다시 하기", "It did not, do it again")}
                    </Button>
                  </div>
                </>
              ) : (
                <>
                  <Labelled
                    label={
                      p.overrule
                        ? t("덧붙일 말", "Anything to add")
                        : t("덧붙일 말 (선택)", "Anything to add (optional)")
                    }
                    help={
                      maker
                        ? t(
                            "위의 내용은 돌려보낼 때 함께 전달되니 덧붙일 말만 적으세요. 뒤의 모든 에이전트가 사람의 결정으로 따릅니다.",
                            "What is said above goes back with it, so add only what is missing. Every later agent follows it as a person's decision.",
                          )
                        : t(
                            "뒤의 모든 에이전트가 사람의 결정으로 따릅니다.",
                            "Every later agent follows it as a person's decision.",
                          )
                    }
                  >
                    <textarea
                      rows={3}
                      value={note}
                      placeholder={t(
                        "예: 빈 목록은 호출하는 쪽에서 막습니다",
                        "For example: an empty list is already refused by the caller",
                      )}
                      onChange={(e) => setNote(e.target.value)}
                    />
                  </Labelled>
                  <div className="row wrap">
                    {maker && (
                      <Button
                        kind="pri"
                        busy={busy}
                        onClick={() => decide({ action: "restart", step: maker.id, note })}
                      >
                        {t(`${maker.name || maker.id}부터 다시 하기`, `Go back to ${maker.name || maker.id}`)}
                      </Button>
                    )}
                    {!maker && (
                      <Button kind="pri" busy={busy} onClick={() => decide({ action: "retry", note })}>
                        {t("이 스텝 다시 하기", "Try this step again")}
                      </Button>
                    )}
                    <Menu
                      name={t("다른 방법", "Other ways")}
                      disabled={busy}
                      items={[
                        ...(maker
                          ? [
                              {
                                name: t("이 스텝만 다시 하기", "Only this step again"),
                                help: t(
                                  `한 일은 그대로 두고 ${name}만 다시 합니다`,
                                  `The work stays as it is, and only ${name} is done again`,
                                ),
                                run: () => void decide({ action: "retry", note }),
                              },
                            ]
                          : []),
                        {
                          name: t("다른 스텝으로 돌아가기", "Go back to another step"),
                          help: t("어디서부터 어떻게 다시 할지 고릅니다", "Choose from where, and what is kept"),
                          run: () => setAgain(true),
                        },
                        ...(!step.lock || p.overrule
                          ? [
                              {
                                name: p.overrule
                                  ? t("리뷰를 넘기고 이어 가기", "Overrule the review and go on")
                                  : t("건너뛰고 이어 가기", "Go on without it"),
                                help: note.trim()
                                  ? t(
                                      "적은 이유가 기록과 PR에 남습니다",
                                      "Your reason goes on the record and into the pull request",
                                    )
                                  : t("위에 이유를 먼저 적어야 합니다", "Say why in the box above first"),
                                off: !note.trim(),
                                run: () => void decide({ action: "skip", note }),
                              },
                            ]
                          : []),
                      ]}
                    />
                  </div>
                  {(!step.lock || p.overrule) && (
                    <p className="sub">
                      {t(
                        "통과하지 못한 채로 넘기려면 이유를 적어야 합니다. 이유는 기록과 PR에 남고, 최종 승인 때 다시 보여 드립니다.",
                        "To go on although it did not pass, say why. The reason goes on the record and into the pull request, and comes up again at the last approval.",
                      )}
                    </p>
                  )}
                  {step.lock && !p.overrule && (
                    <p className="sub">
                      {t(
                        "팀 표준이 정한 스텝이라 건너뛸 수 없습니다.",
                        "The team standard requires this step, so it cannot be skipped.",
                      )}
                    </p>
                  )}
                </>
              )}
            </>
          )}
          <div className="row">
            <Button kind="ghost" onClick={() => go("runs", view.run.id)}>
              {t("로그와 진행 보기", "See the log and progress")}
            </Button>
            <Button kind="ghost" className="bad" onClick={() => setStopping(true)}>
              {t("실행 중단", "Stop the run")}
            </Button>
          </div>
        </div>
      </div>
      {stopping && (
        <StopRun busy={busy} onClose={() => setStopping(false)} onStop={() => void decide({ action: "stop" })} />
      )}
      {file && (
        <Dialog huge title={t("바뀐 코드", "The code")} onClose={() => setFile("")}>
          <div style={{ height: "68vh", display: "flex", margin: "0 -18px -18px" }}>
            <CodeView v={view} start={file} total={view.change} />
          </div>
        </Dialog>
      )}
      {again && (
        <Again
          view={view}
          until={wait.step}
          busy={busy}
          onClose={() => setAgain(false)}
          onDone={(s, n, how) => decide({ action: "restart", step: s, note: n, how })}
        />
      )}
    </div>
  );
}
