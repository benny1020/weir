import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { call, go, refresh, toast, useAction, useCore, useKept, useTick } from "../lib/core";
import { modelWord } from "../lib/crew";
import type { Artifact, Json, Message, RunView, Step, Wait } from "../lib/types";
import { ago, t } from "../lib/words";
import { Icon } from "../ui/icons";
import { PipelineMap } from "../ui/Map";
import { Button, Dialog, Diff, Empty, Labelled, Loading, Markdown, Tabs } from "../ui/parts";
import { stepStatus, useRunMap } from "./Run";
import { waitWord } from "./Inbox";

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
    { steps, triggers, crew, status } = useRunMap(view);
  const now = steps.find((s) => ["running", "sleeping"].includes(status[s.id]));
  const working = ["running", "queued", "sleeping"].includes(r.status);
  const title = working
    ? now
      ? t(`${now.name || now.id} 하는 중`, `Working on: ${now.name || now.id}`)
      : t("이어서 진행합니다", "Going on")
    : r.status === "rejected"
      ? t("반려했습니다", "Rejected")
      : r.status === "done"
        ? t("모두 끝났습니다", "All done")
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
      <div className="row" role="status" style={{ padding: "14px 20px", borderBottom: "1px solid var(--line)" }}>
        {working && <span className="spin" style={{ color: "var(--blue-ink)" }} />}
        <b style={{ fontWeight: 600 }}>{title}</b>
        <span className="sub grow cut">
          {working
            ? t(
                "다시 결정할 것이 생기면 이 화면이 바뀝니다. 다른 일을 보셔도 됩니다.",
                "This page changes when there is something to decide again. You can leave it.",
              )
            : r.error}
        </span>
        <button type="button" className="link" onClick={() => go("runs", r.id)}>
          {t("진행 보기", "See the run")}
        </button>
      </div>
      <PipelineMap
        steps={steps}
        triggers={triggers}
        crew={crew}
        status={status}
        onSelect={(s) => go("runs", r.id, s)}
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
        <div className="sub cut">{sub ?? [view.repository?.name, view.pipeline.name].filter(Boolean).join(", ")}</div>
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
                  x === "done"
                    ? "done"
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
    [quote, setQuote] = useState("");
  const [busy, run] = useAction();
  const chosen = (d: Json) => {
    const c = picked[d.key];
    return typeof c === "string" ? !!c : !!c?.text?.trim();
  };
  const open = p.decisions.filter((d: Json) => !chosen(d)).length,
    unseen = p.must_view.filter((m: Json) => !viewed.includes(m.path));
  const approved = wait.status === "approved",
    answering = view.messages.some((m) => m.status === "pending");
  const decide = (decision: Json) =>
    run(async () => {
      await call("waits.decide", { id: wait.id, decision });
      setDialog("");
      refresh("waits.", "runs.", "overview");
    });
  const approve = () =>
    decide({ action: "approve", choices: picked, viewed, versions: p.artifacts.map((a: Json) => [a.step, a.version]) });
  const label = answering
    ? t("답을 기다리는 중", "Waiting for the answer")
    : open
      ? t(`고를 것 ${open}개 남음`, `${open} left to choose`)
      : unseen.length
        ? t(
            `꼭 볼 파일 ${unseen.length}개 남음`,
            `${unseen.length} file${unseen.length > 1 ? "s" : ""} left to look at`,
          )
        : p.next
          ? t("승인", "Approve")
          : t("승인하고 마치기", "Approve and finish");
  const tabs: [string, string][] = [
    ...(main ? [[main.step, docs.length ? nameOf(main.step) : t("내용", "Contents")] as [string, string]] : []),
    ...(code
      ? [["code", t(`바뀐 코드 ${view.change.files.length}`, `Code ${view.change.files.length}`)] as [string, string]]
      : []),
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
                {t("앞 스텝부터", "Run again")}
              </Button>
              <Button kind="ghost" onClick={() => setDialog("reject")}>
                {t("반려", "Reject")}
              </Button>
              <Button
                kind="go"
                icon="check"
                busy={busy}
                disabled={answering || open > 0 || unseen.length > 0}
                onClick={approve}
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
          {tab === "code" ? (
            <CodeView
              run={r.id}
              must={p.must_view}
              viewed={viewed}
              onView={(f) => !viewed.includes(f) && setViewed([...viewed, f])}
              total={view.change}
            />
          ) : (
            <div className="body scroll">
              <div style={{ maxWidth: 720, margin: "0 auto", display: "flex", flexDirection: "column", gap: 22 }}>
                {tab === "reviews" ? (
                  reviews.map((a) => <Reviews key={a.step} a={a.data} name={nameOf(a.step)} />)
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
                      {shown === main &&
                        p.overruled?.map((o: Json) => (
                          <details key={o.step} className="note wait">
                            <summary style={{ cursor: "pointer" }}>
                              {t(`넘긴 리뷰: ${o.name}. 이유: `, `Overruled: ${o.name}. Why: `)}
                              {o.reason}
                            </summary>
                            <Markdown text={o.said ?? ""} />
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
                            <span className="mono">{unseen.map((m: Json) => m.path).join(", ")}</span>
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
          <Chat
            view={view}
            wait={wait}
            step={view.pipeline.steps.find((s) => s.id === p.chat_with)!}
            quote={quote}
            clear={() => setQuote("")}
            locked={approved}
          />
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
          onDone={(s, note, clean) => decide({ action: "restart", step: s, note, clean })}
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
                <span className="mono cut">{f.path}</span>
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
                      onChange={(e) => onChange({ ...value, [d.key]: { text: e.target.value } })}
                    />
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

function Reviews({ a, name }: { a: Artifact; name: string }) {
  const list = a.reviews ?? [{ agent: name, verdict: a.verdict, conclusion: a.conclusion, findings: a.findings }];
  return (
    <section className="sect" style={{ gap: 12 }}>
      <h3 style={{ fontSize: 15 }}>{name}</h3>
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
                  <span className="sub mono">
                    {" "}
                    {f.file}
                    {f.line > 0 ? `:${f.line}` : ""}
                  </span>
                )}
              </span>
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
  run,
  must = [],
  viewed = [],
  onView,
  total,
}: {
  run: number;
  must?: Json[];
  viewed?: string[];
  onView?: (f: string) => void;
  total?: Json;
}) {
  const { data: files } = useCore<Json[]>("runs.diff", { id: run, sha: total?.lines });
  const [file, setFile] = useState("");
  const list = useMemo(
    () =>
      [...(files ?? [])].sort(
        (a, b) => Number(must.some((m) => m.path === b.path)) - Number(must.some((m) => m.path === a.path)),
      ),
    [files, must],
  );
  const now = file || list[0]?.path || "";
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
        {list.map((f) => {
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
                <span className="mono" style={{ overflowWrap: "anywhere" }}>
                  {f.path}
                </span>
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
      </div>
      <div className="grow" style={{ display: "flex", flexDirection: "column" }}>
        <div className="row" style={{ padding: "9px 16px", borderBottom: "1px solid var(--line)" }}>
          <span className="mono cut grow">{now}</span>
        </div>
        <div className="scroll grow" style={{ padding: "8px 0" }}>
          {data ? <Diff text={data.diff} /> : <Loading />}
        </div>
      </div>
    </div>
  );
}

function Chat({
  view,
  wait,
  step,
  quote,
  clear,
  locked,
}: {
  view: RunView;
  wait: Wait;
  step: Step;
  quote: string;
  clear: () => void;
  locked: boolean;
}) {
  const [text, setText] = useKept(`message ${wait.id}`, ""),
    [busy, run] = useAction(),
    end = useRef<HTMLDivElement>(null),
    box = useRef<HTMLTextAreaElement>(null);
  const list = view.messages.filter((m) => m.step === step.id),
    a = view.agents[step.agents?.[0]?.use ?? ""],
    waiting = list[list.length - 1]?.status === "pending";
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [list.length, waiting]);
  useEffect(() => {
    if (quote) box.current?.focus();
  }, [quote]);
  const send = (body: string) => {
    if (!body.trim() || waiting || busy || locked) return;
    void run(async () => {
      await call("chat.send", { wait: wait.id, text: body, quote: quote || undefined });
      setText("");
      clear();
    });
  };
  const apply = (m: Message) =>
    run(async () => {
      await call("chat.apply", { id: m.id });
      toast(
        t(
          "적용했습니다. 검사를 다시 통과하면 승인할 수 있습니다.",
          "Applied. You can approve once the checks have passed again.",
        ),
      );
      refresh("runs.", "waits.", "overview");
    });
  const ideas = [
    t("더 단순하게 할 수 있나요?", "Can this be simpler?"),
    t("가장 걱정되는 점은요?", "What worries you most?"),
    t("쉬운 말로 다시 설명해 주세요", "Say it again in plain words"),
  ];
  return (
    <aside
      className="sheet"
      style={{ flex: "1 1 0", minWidth: 300 }}
      aria-label={t("에이전트와 대화", "Talk with the agent")}
    >
      <div data-tauri-drag-region className="bar" style={{ minHeight: 46, padding: "6px 14px" }}>
        <span
          className="tile"
          style={{ width: 26, height: 26, borderRadius: 8, fontSize: 12.5, background: a?.color || "var(--blue)" }}
        >
          {a?.name?.[0] ?? "A"}
        </span>
        <b style={{ fontWeight: 600 }}>{a?.name ?? step.id}</b>
        <span className="sub cut">{modelWord(a?.model)}</span>
      </div>
      <div className="grow scroll talk" aria-live="polite">
        {!list.length && (
          <p style={{ color: "var(--ink2)" }}>
            {t(
              "마음에 안 드는 곳이나 궁금한 것을 말해 주세요. 문서에서 문장을 끌어 고르면 그 부분을 집어 말할 수 있습니다.",
              "Say what you would change, or ask anything. Select a sentence in the document to talk about that part.",
            )}
          </p>
        )}
        {list.map((m) =>
          m.role === "person" ? (
            <div key={m.id} className="me">
              {m.quote && <q>{m.quote}</q>}
              {m.body}
            </div>
          ) : (
            <div key={m.id} className="you">
              {m.status === "pending" ? (
                <span className="row sub">
                  <span className="spin" />
                  {t("생각하는 중", "Thinking")}
                  <button type="button" className="link" onClick={() => void call("chat.cancel", { run: view.run.id })}>
                    {t("그만 기다리기", "Stop waiting")}
                  </button>
                </span>
              ) : (
                <span style={{ color: m.status === "failed" ? "var(--red-ink)" : undefined }}>{m.body}</span>
              )}
              {m.proposal && (
                <div className="offer">
                  {m.proposal.edits?.map((e: Json, i: number) => (
                    <div key={i}>
                      <div className="del">- {e.find.trim()}</div>
                      {e.replace.trim() && <div className="add">+ {e.replace.trim()}</div>}
                    </div>
                  ))}
                  {m.proposal.task && <div className="add">{m.proposal.task}</div>}
                  <footer>
                    {m.status === "ready" ? (
                      <>
                        <Button small kind="pri" busy={busy} disabled={locked} onClick={() => apply(m)}>
                          {t("이대로 고치기", "Make this change")}
                        </Button>
                        <Button
                          small
                          kind="ghost"
                          onClick={() =>
                            run(async () => {
                              await call("chat.dismiss", { id: m.id });
                              refresh("runs.");
                            })
                          }
                        >
                          {t("그만두기", "Leave it")}
                        </Button>
                      </>
                    ) : (
                      <span className="sub row">
                        {m.status === "applied" ? (
                          <>
                            <Icon name="check" size={14} width={2.25} />
                            {t("적용함", "Applied")}
                          </>
                        ) : (
                          t("적용하지 않음", "Not applied")
                        )}
                      </span>
                    )}
                  </footer>
                </div>
              )}
            </div>
          ),
        )}
        <div ref={end} />
      </div>
      <div style={{ padding: 12, display: "flex", flexDirection: "column", gap: 8 }}>
        {!list.length && (
          <div className="row wrap" style={{ gap: 6 }}>
            {ideas.map((x) => (
              <Button key={x} small onClick={() => send(x)} disabled={busy || locked}>
                {x}
              </Button>
            ))}
          </div>
        )}
        {quote && (
          <div className="note row" style={{ padding: "7px 10px" }}>
            <span className="grow cut">“{quote}”</span>
            <Button small kind="ghost" icon="x" name={t("인용 빼기", "Remove the quote")} onClick={clear} />
          </div>
        )}
        <div style={{ border: "1px solid var(--line2)", borderRadius: 13, background: "var(--field)", padding: 4 }}>
          <textarea
            ref={box}
            rows={3}
            value={text}
            disabled={locked}
            aria-label={t("에이전트에게 말하기", "Message to the agent")}
            style={{ border: 0, background: "none", resize: "none", outline: 0 }}
            placeholder={t("고쳤으면 하는 점을 말해 주세요", "Say what you would change")}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && e.keyCode !== 229) {
                e.preventDefault();
                send(text);
              }
            }}
          />
          <div className="row" style={{ padding: "0 4px 4px 10px" }}>
            <span className="sub grow">{t("채팅으로는 승인되지 않습니다", "Talking never approves anything")}</span>
            <Button
              small
              kind="pri"
              icon="send"
              name={t("보내기", "Send")}
              busy={busy || waiting}
              disabled={!text.trim() || locked}
              onClick={() => send(text)}
            />
          </div>
        </div>
      </div>
    </aside>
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
          "실행이 여기서 끝납니다. 고쳐서 이어 가려면 채팅으로 말하거나 앞 스텝부터 다시 돌리세요.",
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

export function Again({
  view,
  until,
  busy,
  onClose,
  onDone,
  from,
}: {
  view: RunView;
  until?: string;
  busy: boolean;
  onClose: () => void;
  onDone: (step: string, note: string, clean: boolean) => void;
  from?: string;
}) {
  const steps = view.pipeline.steps,
    last = until ? steps.findIndex((s) => s.id === until) : steps.length;
  const able = steps.filter((s, i) => i < last && s.use !== "core/approval" && stepStatus(view, s) !== "later");
  const [step, setStep] = useState(from ?? able[able.length - 1]?.id ?? steps[0].id),
    [note, setNote] = useState(""),
    [clean, setClean] = useState(false);
  const i = clean ? 0 : steps.findIndex((s) => s.id === step),
    lost = steps.slice(i).filter((s) => stepStatus(view, s) === "done"),
    out = lost.filter((s) => view.outside.includes(s.id));
  return (
    <Dialog title={t("다시 실행", "Run again")} onClose={onClose}>
      <Labelled label={t("어느 스텝부터", "From which step")}>
        <select value={step} disabled={clean} onChange={(e) => setStep(e.target.value)}>
          {able.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name || s.id}
            </option>
          ))}
        </select>
      </Labelled>
      <Labelled label={t("이번에는 무엇을 다르게 할까요?", "What should be different this time?")}>
        <textarea rows={3} value={note} onChange={(e) => setNote(e.target.value)} />
      </Labelled>
      <label className="check">
        <input type="checkbox" checked={clean} onChange={(e) => setClean(e.target.checked)} />
        {t("브랜치와 산출물을 모두 버리고 처음부터", "Throw away the branch and every result and start over")}
      </label>
      {lost.length > 0 && (
        <div className="note wait">
          {t("무효가 되는 것: ", "No longer counts: ")}
          {lost.map((s) => s.name || s.id).join(", ")}
          {out.length > 0 && (
            <>
              <br />
              {t(
                `이미 밖에 반영된 일은 되돌리지 않습니다: ${out.map((s) => s.name || s.id).join(", ")}`,
                `What already happened outside is not undone: ${out.map((s) => s.name || s.id).join(", ")}`,
              )}
            </>
          )}
        </div>
      )}
      <div className="row">
        <Button kind="pri" busy={busy} onClick={() => onDone(step, note, clean)}>
          {t("다시 실행", "Run again")}
        </Button>
        <Button kind="ghost" onClick={onClose}>
          {t("그만두기", "Cancel")}
        </Button>
      </div>
    </Dialog>
  );
}

/** Questions, failures and limits. */
/** Something on this computer stands in the way. Say what to do, and try again afterwards. */
function Need({ p, busy, onRetry }: { p: Json; busy: boolean; onRetry: () => void }) {
  const claude = p.runner === "claude-code",
    tool = claude ? "Claude Code" : p.runner === "codex" ? "Codex" : p.runner;
  const command = {
    "sign-in": claude ? "claude auth login" : "codex login",
    model: claude ? "claude update" : "npm install -g @openai/codex@latest",
  }[p.need as "sign-in" | "model"];
  return (
    <>
      <p style={{ fontSize: 15 }}>
        {p.connection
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
      {!p.connection && (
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
          {t("이 스텝 다시 하기", "Try this step again")}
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

function Other({ view, wait }: { view: RunView; wait: Wait }) {
  const p = wait.payload,
    step = view.pipeline.steps.find((s) => s.id === wait.step)!,
    [icon, , color] = waitWord(wait);
  const [answers, setAnswers] = useState<string[]>([]),
    [note, setNote] = useState(""),
    [usd, setUsd] = useState("5"),
    [again, setAgain] = useState(false),
    [busy, run] = useAction();
  const decide = (decision: Json) =>
    run(async () => {
      await call("waits.decide", { id: wait.id, decision });
      refresh("waits.", "runs.", "overview");
    });
  const name = step.name || step.id,
    // The step whose work was turned down.
    maker = view.pipeline.steps.find((s) => s.id === step.on_fail?.back_to);
  const title = {
    question: t(`${name}: 답이 필요합니다`, `${name} needs an answer`),
    failed: t(`${name}에서 멈췄습니다`, `Stuck at ${name}`),
    unclear: t(`${name}이(가) 끝났는지 알 수 없습니다`, `It is not clear whether ${name} finished`),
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
            <h2 className="grow" style={{ fontSize: 20, fontWeight: 650 }}>
              {title}
            </h2>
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
              {!p.need && (
                <div className="card" style={{ padding: 16 }}>
                  <Markdown
                    text={(p.message ?? "")
                      .replaceAll("[must]", `**${t("꼭 고침", "Must")}**`)
                      .replaceAll("[should]", `**${t("고치면 좋음", "Should")}**`)}
                  />
                </div>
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
                      "앱이 꺼진 순간 밖에 무언가를 보내던 중이었습니다. 두 번 보내지 않도록 멈췄습니다. 실제로 됐는지 확인해 주세요.",
                      "The app closed while it was sending something. It stopped so that nothing is sent twice. Please check whether it went through.",
                    )}
                  </p>
                  <div className="row wrap">
                    <Button kind="pri" busy={busy} onClick={() => decide({ action: "skip" })}>
                      {t("됐습니다, 다음으로", "It went through, go on")}
                    </Button>
                    <Button busy={busy} onClick={() => decide({ action: "retry" })}>
                      {t("안 됐습니다, 다시 하기", "It did not, do it again")}
                    </Button>
                  </div>
                </>
              ) : (
                <>
                  <Labelled
                    label={t("정해 줄 것이나 전할 말", "What you decide, or want to say")}
                    help={t(
                      "뒤의 모든 에이전트가 사람의 결정으로 따릅니다.",
                      "Every later agent follows it as a person's decision.",
                    )}
                  >
                    <textarea
                      rows={3}
                      value={note}
                      placeholder={t(
                        "예: 이 테스트는 외부 서버가 꺼져서 실패합니다",
                        "For example: this test fails because a server is down",
                      )}
                      onChange={(e) => setNote(e.target.value)}
                    />
                  </Labelled>
                  <div className="row wrap">
                    {maker && (
                      <Button
                        kind="pri"
                        busy={busy}
                        onClick={() => decide({ action: "restart", step: maker.id, note, clean: false })}
                      >
                        {t(`${maker.name || maker.id}부터 다시 하기`, `Go back to ${maker.name || maker.id}`)}
                      </Button>
                    )}
                    <Button
                      kind={maker ? undefined : "pri"}
                      busy={busy}
                      onClick={() => decide({ action: "retry", note })}
                    >
                      {t("이 스텝 다시 하기", "Try this step again")}
                    </Button>
                    <Button onClick={() => setAgain(true)}>{t("앞 스텝부터", "From an earlier step")}</Button>
                    {(!step.lock || p.overrule) && (
                      <Button
                        kind="ghost"
                        busy={busy}
                        disabled={!!p.overrule && !note.trim()}
                        onClick={() => decide({ action: "skip", note })}
                      >
                        {p.overrule
                          ? t("리뷰를 넘기고 이어 가기", "Overrule the review and go on")
                          : t("건너뛰고 이어 가기", "Go on without it")}
                      </Button>
                    )}
                  </div>
                  {!!p.overrule && (
                    <p className="sub">
                      {t(
                        "리뷰를 넘기려면 이유를 적어야 합니다. 이유는 기록과 PR에 남고, 최종 승인 때 지적과 함께 다시 보여 드립니다.",
                        "To overrule the review, say why. The reason goes on the record and into the pull request, and comes up again at the last approval.",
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
            <Button kind="ghost" className="bad" busy={busy} onClick={() => decide({ action: "stop" })}>
              {t("실행 중단", "Stop the run")}
            </Button>
          </div>
        </div>
      </div>
      {again && (
        <Again
          view={view}
          until={wait.step}
          busy={busy}
          onClose={() => setAgain(false)}
          onDone={(s, n, clean) => decide({ action: "restart", step: s, note: n, clean })}
        />
      )}
    </div>
  );
}
