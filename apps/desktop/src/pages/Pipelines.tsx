import { useEffect, useMemo, useRef, useState } from "react";
import {
  call,
  download,
  forget,
  go,
  inApp,
  pickFile,
  pickTarget,
  recall,
  refresh,
  toast,
  useAction,
  useCore,
} from "../lib/core";
import { useCrew, useStarts } from "../lib/crew";
import { freeId, slug, setTop } from "../lib/edit";
import type { Json, Step } from "../lib/types";
import { inOrder } from "../lib/pipelines";
import { said } from "../lib/said";
import { pickWord, t, with_ } from "../lib/words";
import { openUrl } from "../lib/core";
import { Icon } from "../ui/icons";
import { PipelineMap } from "../ui/Map";
import { ByWords } from "../ui/ByWords";
import { Button, Dialog, Empty, inline, Labelled, Loading, Switch } from "../ui/parts";
import { Leaving, Reaches } from "./Deploy";

/** The repository that a new pipeline is wanted for. */
export const NEW = "new pipeline";
/** The word in the file for a pipeline that works in any repository, and one of ours for work without code. */
const ANY = "any",
  NONE = "-";

export function PipelinesPage() {
  const { data } = useCore<Json[]>("pipelines.list"),
    starts = useStarts(),
    // From the page of a repository somebody comes here to make one for it. That holds for this visit alone.
    [wanted] = useState<string>(() => recall(NEW) ?? ""),
    [dialog, setDialog] = useState<"" | "new" | "import">(wanted ? "new" : ""),
    [out, setOut] = useState<Json>(null),
    [up, setUp] = useState<Json>(null),
    [, run] = useAction();
  const first = useRef(true);
  useEffect(() => forget(NEW), []);
  const toggle = (p: Json, on: boolean) =>
    run(async () => {
      await call("pipelines.toggle", { id: p.id, on });
      refresh("pipelines.");
    });
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1 className="grow">{t("파이프라인", "Pipelines")}</h1>
        <Button icon="bring" onClick={() => setDialog("import")}>
          {t("가져오기", "Import")}
        </Button>
        <Button kind="pri" icon="plus" onClick={() => setDialog("new")}>
          {t("새 파이프라인", "New pipeline")}
        </Button>
      </div>
      {!data ? (
        <Loading />
      ) : !data.length ? (
        <Empty title={t("아직 파이프라인이 없습니다", "No pipelines yet")}>
          <p>
            {t(
              "팀 표준이나 OpenAI, Anthropic의 방식에서 골라 시작하세요.",
              "Start from the team standard, or from how OpenAI and Anthropic work.",
            )}
          </p>
          <Button kind="pri" onClick={() => setDialog("new")}>
            {t("템플릿 고르기", "Pick a template")}
          </Button>
        </Empty>
      ) : (
        <div className="body scroll" style={{ paddingTop: 12 }}>
          <table className="table">
            <thead>
              <tr>
                <th>{t("이름", "Name")}</th>
                <th>{t("레포지토리", "Repository")}</th>
                <th>{t("시작 조건", "Starts when")}</th>
                <th>{t("이력", "History")}</th>
                <th>{t("버전", "Version")}</th>
                <th>{t("켜짐", "On")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {inOrder(data).map((p) => (
                <tr
                  key={p.id}
                  tabIndex={0}
                  onClick={() => go("pipelines", p.id)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && e.target === e.currentTarget) go("pipelines", p.id);
                  }}
                >
                  <td className="roomy">
                    <b style={{ fontWeight: 600 }}>{p.name ?? p.id}</b>
                    <div className="sub two" title={p.description}>
                      {p.description || t(`${p.steps ?? 0}개 스텝`, `${p.steps ?? 0} steps`)}
                    </div>
                  </td>
                  <td>
                    {p.repository === "any" ? (
                      <span className="sub" style={{ whiteSpace: "nowrap" }}>
                        {t("시작할 때 고름", "Picked at the start")}
                      </span>
                    ) : (
                      <span style={{ whiteSpace: "nowrap" }}>{p.repository}</span>
                    )}
                  </td>
                  <td className={p.problem ? "roomy" : undefined}>
                    <span className="row wrap" style={{ gap: 5 }}>
                      {(p.triggers ?? []).map((x: string, i: number) => (
                        <span key={i} className="chip">
                          {p.problem?.use === x && <i className="dot bad" />}
                          {starts(x)}
                        </span>
                      ))}
                    </span>
                    {p.problem && (
                      <div className="sub failing" title={said(p.problem.text)}>
                        {t(
                          `${with_(starts(p.problem.use), "으로는", "로는")} 새 일이 시작되지 않습니다. `,
                          `No work starts from ${starts(p.problem.use)}. `,
                        )}
                        {inline(said(p.problem.text))}
                      </div>
                    )}
                  </td>
                  <td>
                    <button
                      type="button"
                      className="recent"
                      aria-label={t(`${p.name ?? p.id} 이력 보기`, `History of ${p.name ?? p.id}`)}
                      title={t(
                        "이력 보기. 초록 완료, 빨강 실패나 반려, 노랑 내 차례, 파랑 진행 중",
                        "See the history. Green done, red failed or rejected, amber your turn, blue working",
                      )}
                      onClick={(e) => {
                        e.stopPropagation();
                        go("history", p.id);
                      }}
                    >
                      {[...p.recent].reverse().map((r: Json) => (
                        <i
                          key={r.id}
                          style={{
                            width: 5,
                            height: 18,
                            borderRadius: 2,
                            background:
                              {
                                done: "var(--go)",
                                failed: "var(--red)",
                                rejected: "var(--red)",
                                waiting: "var(--amber)",
                                running: "var(--blue-line)",
                                sleeping: "var(--blue-line)",
                                queued: "var(--blue-line)",
                              }[r.status as string] ?? "var(--hold)",
                          }}
                        />
                      ))}
                      <span className="link">{p.recent.length ? t("보기", "See") : t("아직 없음", "None yet")}</span>
                    </button>
                  </td>
                  <td>
                    {p.errors > 0 ? (
                      <span className="chip bad">{t(`고칠 곳 ${p.errors}`, `${p.errors} to fix`)}</span>
                    ) : !p.number ? (
                      <span className="chip wait">{t("초안", "Draft")}</span>
                    ) : (
                      <span className="row" style={{ gap: 6 }}>
                        v{p.number}
                        {p.changed && <span className="chip wait">{t("배포 안 한 변경", "Not deployed")}</span>}
                      </span>
                    )}
                    {p.newer && (
                      <button
                        type="button"
                        className="link"
                        style={{ fontSize: 12.5 }}
                        onClick={(e) => {
                          e.stopPropagation();
                          setUp(p);
                        }}
                      >
                        {t(`새 표준 v${p.newer}`, `Standard v${p.newer}`)}
                      </button>
                    )}
                  </td>
                  <td>
                    {p.number && (
                      <Switch
                        label={t(`${p.name} 켜기`, `${p.name} on`)}
                        on={p.active}
                        onChange={(on) => toggle(p, on)}
                      />
                    )}
                  </td>
                  <td style={{ textAlign: "right" }}>
                    <Button
                      small
                      kind="ghost"
                      icon="share"
                      name={t("파일로 내보내기", "Export as a file")}
                      onClick={(e) => {
                        e.stopPropagation();
                        setOut(p);
                      }}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {dialog === "new" && (
        <New
          taken={data?.map((p) => p.id) ?? []}
          wanted={first.current ? wanted : ""}
          onClose={() => {
            first.current = false;
            setDialog("");
          }}
        />
      )}
      {dialog === "import" && <Import onClose={() => setDialog("")} />}
      {out && <Export p={out} onClose={() => setOut(null)} />}
      {up && <Upgrade p={up} onClose={() => setUp(null)} />}
    </div>
  );
}

function New({ taken, wanted, onClose }: { taken: string[]; wanted: string; onClose: () => void }) {
  const { data } = useCore<Json[]>("templates.list"),
    { data: repos } = useCore<Json[]>("repositories.list"),
    crew = useCrew(),
    [busy, run] = useAction();
  const [pick, setPick] = useState("development"),
    [repo, setRepo] = useState(wanted),
    [name, setName] = useState(""),
    box = useRef<HTMLSelectElement>(null);
  const x = data?.find((d) => d.id === pick),
    // Chosen and not guessed: with several of them a guess would be the wrong one without anybody noticing.
    empty = repos?.length === 0,
    // One that is gone by now is none.
    there = [ANY, NONE].includes(repo) || repos?.some((r) => r.id === repo),
    chosen = there ? repo : repos?.length === 1 ? repos[0].id : "",
    where = chosen === NONE && x?.code ? "" : chosen;
  const steps = useMemo<Step[]>(() => x?.steps ?? [], [x]);
  const own = ![ANY, NONE, ""].includes(where);
  const make = () =>
    run(async () => {
      const id = freeId(
        taken,
        slug([own ? where : "", name ? slug(name) || pick : pick].filter(Boolean).join("-")) || pick,
      );
      await call("pipelines.create", {
        id,
        template: pick,
        repository: where === NONE ? undefined : where,
        name: name.trim() || undefined,
      });
      refresh("pipelines.");
      go("pipelines", id);
    });
  return (
    <Dialog huge title={t("새 파이프라인", "New pipeline")} onClose={onClose}>
      <div className="row wrap" style={{ gap: 12, alignItems: "flex-start" }}>
        <div style={{ flex: "0 1 420px" }}>
          <Labelled
            label={t("어느 레포지토리에서 일하나요?", "Which repository is it for?")}
            help={
              where === ANY &&
              t(
                "직접 시작만 됩니다. 티켓이나 예약으로 시작하려면 하나를 고르세요.",
                "Starts by hand only. Choose one repository to start from tickets or on a schedule.",
              )
            }
          >
            <select ref={box} value={where} onChange={(e) => setRepo(e.target.value)}>
              <option value="" disabled>
                {empty
                  ? t("등록된 레포지토리가 없습니다", "No repository yet")
                  : t("레포지토리를 고르세요", "Choose a repository")}
              </option>
              {repos?.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.repository?.name ?? r.id}
                </option>
              ))}
              <option value={ANY}>
                {t("모든 레포지토리 (시작할 때 고름)", "Any repository (picked at the start)")}
              </option>
              {x && !x.code && (
                <option value={NONE}>{t("없음 (코드를 쓰지 않는 일)", "None (work without code)")}</option>
              )}
            </select>
          </Labelled>
        </div>
        <Button
          className="beside"
          kind={empty && !where ? "pri" : undefined}
          icon="plus"
          onClick={() => go("repositories")}
        >
          {t("레포지토리 추가", "Add a repository")}
        </Button>
      </div>
      {!data ? (
        <Loading />
      ) : (
        <div style={{ display: "flex", gap: 20, minHeight: 0 }}>
          <div className="list" style={{ width: 270, flex: "none", display: "flex", flexDirection: "column", gap: 2 }}>
            {data.map((d) => (
              <button
                type="button"
                key={d.id}
                className="item"
                aria-current={d.id === pick}
                onClick={() => setPick(d.id)}
              >
                <span className="grow">
                  <b style={{ display: "block", fontWeight: 600 }}>{pickWord(d.name)}</b>
                  <span className="sub">{pickWord(d.line)}</span>
                </span>
              </button>
            ))}
            <span className="grow" />
            <ByWords />
          </div>
          {x && (
            <div className="grow col" style={{ gap: 14 }}>
              <div className="row wrap">
                <h3 style={{ fontSize: 17, fontWeight: 650 }}>{pickWord(x.name)}</h3>
                <span className="chip">{pickWord(x.kind)}</span>
              </div>
              <div
                style={{
                  height: 290,
                  display: "flex",
                  borderRadius: 12,
                  overflow: "hidden",
                  boxShadow: "0 0 0 1px var(--line)",
                }}
              >
                <PipelineMap key={x.id} still steps={steps} triggers={[{ use: "core/manual" }]} crew={crew} />
              </div>
              <ul style={{ paddingLeft: 18, lineHeight: 1.65 }}>
                {pickWord({ ko: x.why.ko.join("\n"), en: x.why.en.join("\n") })
                  .split("\n")
                  .map((w) => (
                    <li key={w}>{w}</li>
                  ))}
              </ul>
              {x.source && (
                <p className="sub">
                  {t("출처: ", "Source: ")}
                  {[x.source, ...(x.more ?? [])].map((s: Json, i: number) => (
                    <span key={s.url}>
                      {i > 0 && ", "}
                      <button type="button" className="link" style={{ fontSize: 12.5 }} onClick={() => openUrl(s.url)}>
                        {s.title}
                      </button>
                    </span>
                  ))}
                  {t(
                    ". 공개된 내용을 옮긴 것이고, 모델과 지침은 우리가 채웠습니다.",
                    ". Taken from what was published. The models and instructions are ours.",
                  )}
                </p>
              )}
              <div className="row wrap" style={{ gap: 12, alignItems: "flex-end" }}>
                <div style={{ flex: "1 1 180px" }}>
                  <Labelled label={t("이름", "Name")}>
                    <input
                      type="text"
                      value={name}
                      placeholder={pickWord(x.name)}
                      onChange={(e) => setName(e.target.value)}
                    />
                  </Labelled>
                </div>
                <Button kind="pri" busy={busy} disabled={!where} onClick={make}>
                  {t("이 방식으로 만들기", "Use this")}
                </Button>
                {!where && (
                  <button
                    type="button"
                    className="link"
                    style={{ paddingBottom: 8 }}
                    onClick={() => (empty ? go("repositories") : box.current?.focus())}
                  >
                    {empty
                      ? t("먼저 레포지토리를 추가해 주세요", "Add a repository first")
                      : t("먼저 레포지토리를 골라 주세요", "Choose a repository first")}
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </Dialog>
  );
}

function Export({ p, onClose }: { p: Json; onClose: () => void }) {
  const [all, setAll] = useState(true),
    [busy, run] = useAction(),
    name = `${p.id}.${all ? "zip" : "yml"}`;
  const save = () =>
    run(async () => {
      const to = inApp ? await pickTarget(name) : null;
      if (inApp && !to) return;
      const r = await call("pipelines.export", { id: p.id, all, to: to ?? undefined });
      if (r.body)
        download(
          r.name,
          Uint8Array.from(atob(r.body), (c) => c.charCodeAt(0)),
          "application/octet-stream",
        );
      toast(t("내보냈습니다", "Exported"));
      onClose();
    });
  return (
    <Dialog title={t(`${p.name} 내보내기`, `Export ${p.name}`)} onClose={onClose}>
      <div className="col" style={{ gap: 8 }}>
        <label className="pick">
          <input type="radio" name="all" checked={all} onChange={() => setAll(true)} />
          <span>
            <b style={{ fontWeight: 600 }}>{t("에이전트와 규칙까지 (.zip)", "With its agents and rules (.zip)")}</b>
            <span className="sub" style={{ display: "block" }}>
              {t("다른 컴퓨터에서 바로 쓸 수 있습니다.", "Ready to use on another computer.")}
            </span>
          </span>
        </label>
        <label className="pick">
          <input type="radio" name="all" checked={!all} onChange={() => setAll(false)} />
          <span>
            <b style={{ fontWeight: 600 }}>{t("파이프라인만 (.yml)", "The pipeline only (.yml)")}</b>
            <span className="sub" style={{ display: "block" }}>
              {t("Git에 올리거나 고쳐서 다시 가져오기 좋습니다.", "Good for Git, or for editing and bringing back.")}
            </span>
          </span>
        </label>
      </div>
      <p className="sub">
        {t(
          "키와 비밀값은 어떤 경우에도 들어가지 않습니다. 확장은 이름과 버전만 적힙니다.",
          "Keys and secrets are never included. Extensions are named with their version only.",
        )}
      </p>
      <div>
        <Button kind="pri" busy={busy} onClick={save}>
          {t("내보내기", "Export")}
        </Button>
      </div>
    </Dialog>
  );
}

function Import({ onClose }: { onClose: () => void }) {
  const [src, setSrc] = useState<Json>({}),
    [text, setText] = useState(""),
    [look, setLook] = useState<Json>(null),
    [id, setId] = useState(""),
    [repo, setRepo] = useState(""),
    [swap, setSwap] = useState<Record<string, string>>({}),
    [busy, run] = useAction();
  const { data: agents } = useCore<Json[]>("agents.list");
  const read = (from: Json) =>
    run(async () => {
      const p = await call("pipelines.preview", from);
      setSrc(from);
      setLook(p);
      if (p.ok) {
        setId(freeId(p.taken, slug(p.name) || "imported"));
        setRepo(p.repository.state === "here" ? p.repository.name : (p.repository.choices[0] ?? ""));
        setSwap({});
      }
    });
  const file = async (f: File) => {
    const b = new Uint8Array(await f.arrayBuffer());
    let s = "";
    b.forEach((c) => {
      s += String.fromCharCode(c);
    });
    void read({ body: btoa(s) });
  };
  const missing = look?.ok ? look.agents.filter((a: Json) => a.state === "missing" && !swap[a.use]) : [];
  const done = () =>
    run(async () => {
      const r = await call("pipelines.import", {
        ...src,
        id,
        swap,
        repository: look.repository.state === "none" ? undefined : repo,
      });
      refresh();
      toast(
        r.renamed.length
          ? t(
              `가져왔습니다. 이름이 겹친 에이전트는 새 버전으로 넣었습니다: ${r.renamed.map((x: Json) => x.to).join(", ")}`,
              `Imported. Agents with a taken version came in as a new one: ${r.renamed.map((x: Json) => x.to).join(", ")}`,
            )
          : t("초안으로 가져왔습니다. 확인하고 배포하세요.", "Imported as a draft. Look at it, then deploy."),
      );
      go("pipelines", r.id);
    });
  const state = (s: string) =>
    (
      ({
        same: ["ok", t("이미 같음", "already here")],
        here: ["ok", t("있음", "here")],
        new: ["ok", t("함께 가져옴", "comes along")],
        differs: ["wait", t("내용이 달라 새 버전으로 넣음", "differs, added as a new version")],
        missing: ["bad", t("없음", "missing")],
        "other version": ["wait", t("다른 버전이 설치됨", "another version is installed")],
      }) as Record<string, string[]>
    )[s] ?? ["", s];
  return (
    <Dialog wide={!!look?.ok} title={t("파이프라인 가져오기", "Import a pipeline")} onClose={onClose}>
      {!look?.ok ? (
        <>
          <div
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault();
              const f = e.dataTransfer.files[0];
              if (f) void file(f);
            }}
          >
            <Labelled
              label={t(
                ".yml이나 .zip을 끌어다 놓거나, 내용을 붙여 넣으세요",
                "Drop a .yml or .zip here, or paste the text",
              )}
            >
              <textarea
                className="mono"
                rows={11}
                value={text}
                placeholder={"version: 1\nname: …\nsteps:"}
                onChange={(e) => setText(e.target.value)}
              />
            </Labelled>
          </div>
          {look && !look.ok && (
            <div className="note bad">
              {look.error.line ? t(`${look.error.line}번째 줄: `, `Line ${look.error.line}: `) : ""}
              {said(look.error.message)}
            </div>
          )}
          <div className="row">
            <Button kind="pri" busy={busy} disabled={!text.trim()} onClick={() => read({ text })}>
              {t("확인하기", "Check it")}
            </Button>
            {inApp ? (
              <Button
                icon="folder"
                onClick={async () => {
                  const f = await pickFile(["yml", "yaml", "zip"]);
                  if (f) void read({ from: f });
                }}
              >
                {t("파일 고르기", "Choose a file")}
              </Button>
            ) : (
              <label className="btn">
                <Icon name="folder" size={15} />
                {t("파일 고르기", "Choose a file")}
                <input
                  type="file"
                  accept=".yml,.yaml,.zip"
                  className="sr"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) void file(f);
                  }}
                />
              </label>
            )}
          </div>
        </>
      ) : (
        <>
          <p>
            {t(
              `스텝 ${look.steps.length}개를 읽었습니다. 가져오면 꺼진 초안이 되고, 배포하기 전에는 돌지 않습니다.`,
              `Read ${look.steps.length} steps. It comes in as a draft and does nothing until you deploy it.`,
            )}
          </p>
          <div className="card">
            {[
              ...(look.standard ? [{ ...look.standard, kind: t("팀 표준", "Team standard") }] : []),
              ...look.agents.map((a: Json) => ({ ...a, kind: t("에이전트", "Agent") })),
              ...look.extensions.map((a: Json) => ({ ...a, kind: t("확장", "Extension") })),
              ...look.rules.map((r: Json) => ({
                use: r.file,
                state: r.state === "differs" ? "here" : r.state,
                kind: t("규칙", "Rules"),
              })),
            ].map((x: Json, i: number) => {
              const [c, w] = state(x.state);
              return (
                <div
                  key={x.use}
                  className="row"
                  style={{ padding: "9px 14px", borderTop: i ? "1px solid var(--line)" : 0 }}
                >
                  <i className={`dot ${swap[x.use] ? "ok" : c}`} />
                  <span className="sub" style={{ width: 70 }}>
                    {x.kind}
                  </span>
                  <span className="mono grow cut">{x.use}</span>
                  {x.state === "missing" && x.kind === t("에이전트", "Agent") ? (
                    <select
                      aria-label={x.use}
                      style={{ width: 230 }}
                      value={swap[x.use] ?? ""}
                      onChange={(e) => setSwap({ ...swap, [x.use]: e.target.value })}
                    >
                      <option value="">{t("대신 쓸 에이전트 고르기", "Pick one to use instead")}</option>
                      {agents?.map((a) => (
                        <option key={a.id} value={`${a.id}@${a.version}`}>
                          {a.agent?.name ?? a.id}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <span className="sub">{w}</span>
                  )}
                </div>
              );
            })}
          </div>
          {!!look.reach?.length && (
            <section className="sect">
              <h3>{t("이 컴퓨터와 밖에서 하는 일", "What it does on this computer and outside")}</h3>
              <p className="sub" style={{ marginTop: -6 }}>
                {t(
                  "다른 사람이 만든 것이라면 하나씩 확인하세요. 비밀값은 적힌 곳으로만 갑니다.",
                  "If somebody else made it, go through these. A secret goes only where it says here.",
                )}
              </p>
              <Reaches list={look.reach} />
            </section>
          )}
          {look.extensions.some((e: Json) => e.state === "missing") && (
            <div className="note wait">
              {t(
                "없는 확장은 가져온 뒤 확장 화면에서 설치해야 배포할 수 있습니다.",
                "Install the missing extensions before you deploy.",
              )}
            </div>
          )}
          <div className="row wrap" style={{ gap: 12, alignItems: "flex-end" }}>
            <div style={{ width: 220 }}>
              <Labelled label={t("파일 이름", "File name")}>
                <input type="text" className="mono" value={id} onChange={(e) => setId(e.target.value)} />
              </Labelled>
            </div>
            {look.repository.state !== "none" && (
              <div style={{ width: 220 }}>
                <Labelled label={t("이 컴퓨터의 레포지토리", "Repository here")}>
                  <select value={repo} onChange={(e) => setRepo(e.target.value)}>
                    {look.repository.choices.map((c: string) => (
                      <option key={c}>{c}</option>
                    ))}
                  </select>
                </Labelled>
              </div>
            )}
            <Button kind="pri" busy={busy} disabled={!!missing.length || !id} onClick={done}>
              {missing.length
                ? t(`정할 것 ${missing.length}개 남음`, `${missing.length} left to settle`)
                : t("초안으로 가져오기", "Import as a draft")}
            </Button>
            <Button kind="ghost" onClick={() => setLook(null)}>
              {t("다시 고르기", "Choose another")}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}

function Upgrade({ p, onClose }: { p: Json; onClose: () => void }) {
  const [name] = p.standard.split("@"),
    target = `${name}@${p.newer}`,
    [busy, run] = useAction();
  const { data: now } = useCore<Json>("pipelines.get", { id: p.id }),
    next = useMemo(() => (now ? setTop(now.text, "extends", target) : null), [now, target]);
  const { data: check } = useCore<Json>(next ? "pipelines.check" : null, { id: p.id, text: next });
  const leaving = (check?.reach ?? []).filter((r: Json) => r.new);
  const a: Step[] = now?.pipeline?.steps ?? [],
    b: Step[] = check?.pipeline?.steps ?? [],
    word = (s: Step) => s.name || s.id;
  const lines = [
    ...b
      .filter((s) => !a.some((x) => x.id === s.id))
      .map((s) => t(`${word(s)} 스텝이 생깁니다.`, `Adds the step ${word(s)}.`)),
    ...a
      .filter((s) => !b.some((x) => x.id === s.id))
      .map((s) => t(`${word(s)} 스텝이 없어집니다.`, `Removes the step ${word(s)}.`)),
    ...b.flatMap((s) => {
      const o = a.find((x) => x.id === s.id);
      return o && JSON.stringify(o) !== JSON.stringify(s)
        ? [
            t(`${word(s)}의 설정이 바뀝니다: `, `Changes ${word(s)}: `) +
              Object.keys({ ...o, ...s })
                .filter((k) => JSON.stringify((o as Json)[k]) !== JSON.stringify((s as Json)[k]))
                .join(", "),
          ]
        : [];
    }),
  ];
  return (
    <Dialog
      title={t(
        `${with_(p.name, "을", "를")} 표준 ${with_(`v${p.newer}`, "으로", "로")} 올리면`,
        `Moving ${p.name} to standard v${p.newer}`,
      )}
      onClose={onClose}
    >
      {!check ? (
        <Loading />
      ) : (
        <>
          <ul style={{ paddingLeft: 18, lineHeight: 1.7 }}>
            {lines.length ? (
              lines.map((l) => <li key={l}>{l}</li>)
            ) : (
              <li>{t("이 파이프라인에서 달라지는 것은 없습니다.", "Nothing changes for this pipeline.")}</li>
            )}
            <li>
              {t(
                "지금 도는 실행은 시작할 때의 버전으로 끝납니다.",
                "Runs that are working finish on the version they started with.",
              )}
            </li>
          </ul>
          {check.issues
            .filter((i: Json) => i.error)
            .map((i: Json, k: number) => (
              <div key={k} className="note bad">
                {said(i.message)}
              </div>
            ))}
          <Leaving list={leaving} />
          <div className="row">
            <Button
              kind="pri"
              busy={busy}
              disabled={check.issues.some((i: Json) => i.error)}
              onClick={() =>
                run(async () => {
                  await call("pipelines.save", { id: p.id, text: next });
                  await call("pipelines.deploy", { id: p.id, agreed: leaving });
                  refresh("pipelines.");
                  toast(t("올리고 배포했습니다", "Moved and deployed"));
                  onClose();
                })
              }
            >
              {t("올리고 배포", "Move and deploy")}
            </Button>
            <Button kind="ghost" onClick={onClose}>
              {t("나중에", "Later")}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}
