import { useEffect, useMemo, useRef, useState } from "react";
import { call, forget, go, keep, recall, useAction, useCore, useKept } from "../lib/core";
import { inOrder } from "../lib/pipelines";
import { calls, lacking } from "../lib/repositories";
import { said } from "../lib/said";
import type { Json, Outside, Pipeline } from "../lib/types";
import { t } from "../lib/words";
import { useCrew } from "../lib/crew";
import { Along } from "../ui/Along";
import { Button, Empty, Labelled, Loading } from "../ui/parts";
import { StepList } from "../ui/StepList";
import { saveSecrets } from "./Settings";

/** Which repository, for a pipeline that works in any of them. */
export function PickRepository({
  value,
  onChange,
  needs = [],
}: {
  value: string;
  onChange: (id: string) => void;
  /** Commands that the pipeline calls. */
  needs?: string[];
}) {
  const { data } = useCore<Json[]>("repositories.list"),
    list = data ?? [],
    now = list.find((r) => r.id === value);
  useEffect(() => {
    // The one that was used last, or the first of the person's own.
    if (list.length && !now) onChange((list.find((r) => r.id !== "demo-shop") ?? list[0]).id);
  }, [data, now]);
  const lacks = lacking(data, value, needs);
  if (data && !list.length)
    return (
      <div className="note wait row">
        <span className="grow">{t("먼저 일할 레포지토리를 더해 주세요.", "Add the repository to work in first.")}</span>
        <Button small onClick={() => go("repositories")}>
          {t("레포지토리 추가", "Add a repository")}
        </Button>
      </div>
    );
  return (
    <>
      <Labelled label={t("어느 레포지토리에서 할까요?", "In which repository?")}>
        <select value={value} onChange={(e) => onChange(e.target.value)}>
          {list.map((r) => (
            <option key={r.id} value={r.id}>
              {r.repository?.name ?? r.id}
            </option>
          ))}
        </select>
      </Labelled>
      {lacks.length > 0 && (
        <div className="note wait row">
          <span className="grow">
            {t(
              `이 레포지토리에 ${lacks.join(", ")} 명령이 없습니다. 더해야 시작할 수 있습니다.`,
              `This repository has no ${lacks.join(", ")} command yet. Add it to start.`,
            )}
          </span>
          <Button small onClick={() => go("repositories", value)}>
            {t("더하기", "Add it")}
          </Button>
        </div>
      )}
    </>
  );
}
/** One way of working, with what helps to choose: what it is for, how long it is and how often it asks. */
function Way({ p, on, onPick }: { p: Json; on: boolean; onPick: () => void }) {
  const asks = p.approvals
    ? t(
        `사람 승인 ${p.approvals}번`,
        `asks for approval ${["once", "twice"][p.approvals - 1] ?? `${p.approvals} times`}`,
      )
    : t("사람 승인 없음", "never asks for approval");
  return (
    <label className="pick">
      <input type="radio" name="pipeline" checked={on} onChange={onPick} />
      <span className="grow">
        <b>{p.name}</b>
        {p.description && <span className="about">{p.description}</span>}
        <span className="sub">
          {t(`스텝 ${p.steps}개, ${asks}`, `${p.steps} steps, ${asks}`)}
          {p.repository && p.repository !== "any" && t(`, ${p.repository} 전용`, `, for ${p.repository} only`)}
        </span>
        {p.alone && (
          <span className="chip wait">{t("작은 변경은 승인 없이 병합", "Merges small changes on its own")}</span>
        )}
      </span>
    </label>
  );
}
/** What somebody agrees to by taking other repositories along, after the name of the secret or the file. */
function opened({ kind, to, step }: Outside) {
  const [who, command] = (to ?? "").split(/: ([^]*)/);
  if (kind === "file")
    return t(
      `${who}에만 열어 둔 파일. 같이 일하는 에이전트도 읽습니다`,
      `is open for ${who} only. The agents that work in all of them can read it as well`,
    );
  if (step && command)
    return (
      <>
        {t(`→ ${who}의 명령 `, `→ the command of ${who} `)}
        <span className="mono">{command}</span>
      </>
    );
  return `→ ${to}`;
}
/** So many are shown at first. */
const FEW = 4;
/** The one that was used last. For the first time it is the team standard. */
const LAST = "weir-pipeline";
const FIRST = "development";

export function StartPage({ pipeline }: { pipeline?: string }) {
  const { data } = useCore<Json[]>("pipelines.list"),
    crew = useCrew(),
    [busy, run] = useAction();
  const ready = useMemo(() => inOrder(data?.filter((p) => p.number) ?? []), [data]);
  // What was picked is still picked after a visit to the settings.
  const [id, setId] = useState<string>(pipeline ?? recall("start pipeline") ?? ""),
    [every, setEvery] = useState(false),
    [request, setRequest] = useKept("start request", ""),
    [done, setDone] = useState(""),
    [link, setLink] = useState(""),
    [repository, setRepository] = useKept("start repository", ""),
    // Repositories that change together with it. One that is not chosen yet is empty.
    [rows, setRows] = useKept<string[]>("start along", []);
  useEffect(() => {
    if (!ready.length || ready.some((p) => p.id === id)) return;
    const own = ready.filter((p) => !p.id.startsWith("demo")),
      last = localStorage.getItem(LAST);
    setId((own.find((p) => p.id === last) ?? own.find((p) => p.id === FIRST) ?? own[0] ?? ready[0]).id);
  }, [ready]);
  const { data: read } = useCore<{ pipeline: Pipeline }>(id ? "pipelines.get" : null, { id }),
    // Until the next one is read the page stays as it is, or everything below would jump twice.
    before = useRef(read);
  if (read) before.current = read;
  const full = read ?? before.current;
  // The one that is chosen is always there, wherever it stands in the list.
  const { data: repositories } = useCore<Json[]>("repositories.list"),
    box = useRef<HTMLTextAreaElement>(null);
  // Ready to be written in, without scrolling past the choice above it.
  useEffect(() => box.current?.focus({ preventScroll: true }), [ready.length > 0]);
  const now = ready.find((p) => p.id === id),
    // The demo has done its part once there is a repository to work in.
    own = repositories?.some((r) => r.id !== "demo-shop"),
    first = ready.filter((p) => !own || !p.id.startsWith("demo")).slice(0, FEW + (own ? 0 : 1)),
    shown = every ? ready : ready.filter((p) => first.includes(p) || p === now);
  const any = full?.pipeline?.repository === "any",
    // The one that the work is about.
    main = any ? repository : (full?.pipeline?.repository ?? ""),
    needs = useMemo(() => calls(full?.pipeline), [full]),
    along = main ? rows.filter((r) => r && r !== main) : [],
    nameOf = (r: string): string => repositories?.find((x) => x.id === r)?.repository?.name ?? r;
  const lacks = any ? lacking(repositories, repository, needs) : [],
    behind = along.find((r) => lacking(repositories, r, needs).length);
  const { data: ahead } = useCore<{ brought: Outside[]; problem?: string }>(
    read && id && along.length && !behind && !lacks.length ? "runs.ahead" : null,
    { pipeline: id, repository: any ? repository : undefined, along },
  );
  /** What still keeps it from starting, and the way there. */
  const missing =
    repositories && any && !repositories.length
      ? { says: t("먼저 레포지토리를 더해야 합니다", "Add a repository first"), go: () => go("repositories") }
      : !request.trim()
        ? { says: t("무엇이 바뀌면 좋을지 적어 주세요", "Say what should change"), go: () => box.current?.focus() }
        : lacks.length
          ? {
              says: t(
                `레포지토리에 ${lacks.join(", ")} 명령을 더해야 합니다`,
                `The repository needs a ${lacks.join(", ")} command`,
              ),
              go: () => go("repositories", repository),
            }
          : behind
            ? {
                says: t(
                  `${nameOf(behind)}에 ${lacking(repositories, behind, needs).join(", ")} 명령을 더해야 합니다`,
                  `${nameOf(behind)} needs a ${lacking(repositories, behind, needs).join(", ")} command`,
                ),
                go: () => go("repositories", behind),
              }
            : ahead?.problem
              ? {
                  says: t("같이 고칠 레포지토리를 확인해 주세요", "Look at the repositories to change with it"),
                  go: () => document.querySelector(".along")?.scrollIntoView({ block: "center", behavior: "smooth" }),
                }
              : undefined;
  /** Secrets that nobody has saved. It could start, and would stop at the step that needs them. */
  const { data: unsaved } = useCore<string[]>(id && (!any || repository) ? "secrets.missing" : null, {
    id,
    repository: any ? repository : undefined,
    along,
  });
  // One with a slash belongs to an extension, and people know it by the part after it.
  const names = unsaved?.map((n) => n.split("/").pop()).join(", ");
  const others = along.map(nameOf).join(", "),
    onlySecrets = ahead?.brought.every((w) => w.kind === "secret" && w.step);
  const able = !!read && !missing && (!any || !!repository) && (!along.length || !!ahead);
  const begin = () =>
    run(async () => {
      const r = await call("runs.start", {
        pipeline: id,
        repository: any ? repository : undefined,
        along,
        // What was on the screen when the button was pressed.
        agreed: ahead?.brought,
        request: done.trim() ? `${request.trim()}\n\n${t("끝났다고 볼 기준", "Done when")}:\n${done.trim()}` : request,
        title: request.trim().split("\n")[0],
        inputs: link.trim() ? { link: link.trim() } : {},
      });
      setRequest("");
      forget("start pipeline");
      localStorage.setItem(LAST, id);
      go("runs", r.run);
    });
  if (!data)
    return (
      <div className="sheet">
        <Loading />
      </div>
    );
  if (!ready.length)
    return (
      <div className="sheet">
        <Empty title={t("아직 쓸 수 있는 파이프라인이 없습니다", "No pipeline is ready yet")}>
          <p>
            {t(
              "레포지토리를 등록하고 템플릿을 골라 배포하면 여기에서 시작할 수 있습니다.",
              "Add a repository, pick a template and deploy it. Then you can start work here.",
            )}
          </p>
          <div className="row">
            <Button kind="pri" onClick={() => go("repositories")}>
              {t("레포지토리 추가", "Add a repository")}
            </Button>
            <Button onClick={() => go("pipelines")}>{t("파이프라인 보기", "See pipelines")}</Button>
          </div>
        </Empty>
      </div>
    );
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1>{t("새 업무", "New work")}</h1>
      </div>
      <div className="split">
        <div className="scroll" style={{ flex: "1 1 460px", padding: "24px 26px 0" }}>
          <div style={{ maxWidth: 740, margin: "0 auto", display: "flex", flexDirection: "column", gap: 20 }}>
            <Labelled label={t("무엇이 바뀌면 좋겠나요?", "What should change?")}>
              <textarea
                rows={request.length > 300 ? 12 : 5}
                ref={box}
                value={request}
                placeholder={t(
                  "예: 주문을 취소할 때 이유를 고르게 하고 싶어요",
                  "For example: ask why when an order is cancelled",
                )}
                onChange={(e) => setRequest(e.target.value)}
                onKeyDown={(e) => {
                  if ((e.metaKey || e.ctrlKey) && e.key === "Enter" && able) void begin();
                }}
              />
            </Labelled>
            <Labelled
              label={t("다 됐다고 볼 기준은요?", "How will you know it is done?")}
              help={t(
                "몰라도 됩니다. 모르는 것은 에이전트가 물어봅니다.",
                "Leave it empty if you are not sure. The agent asks what it needs.",
              )}
            >
              <textarea
                rows={2}
                value={done}
                placeholder={t(
                  "예: 이유를 고르지 않으면 취소할 수 없다",
                  "For example: an order cannot be cancelled without a reason",
                )}
                onChange={(e) => setDone(e.target.value)}
              />
            </Labelled>
            {any ? (
              <PickRepository value={repository} onChange={setRepository} needs={needs} />
            ) : (
              main && (
                <div className="field">
                  {t("레포지토리", "Repository")}
                  <span className="set">{nameOf(main)}</span>
                </div>
              )
            )}
            {main && (
              <Along
                own={main}
                value={rows}
                onChange={setRows}
                needs={needs}
                problem={ahead?.problem && said(ahead.problem)}
              />
            )}
            {!!ahead?.brought.length && (
              <section className="sect">
                <h3>
                  {onlySecrets
                    ? t(`${others}에도 전달되는 비밀값`, `Secrets that ${others} gets too`)
                    : t("같이 고치면 새로 열리는 것", "What opens because they go together")}
                </h3>
                <ul className="reaches">
                  {ahead.brought.map((w, i) => (
                    <li key={i}>
                      <span className="mono">{w.text}</span>
                      <span className="grow">{opened(w)}</span>
                    </li>
                  ))}
                </ul>
                <p className="sub">
                  {onlySecrets
                    ? t(
                        `배포할 때는 ${nameOf(main)}에만 가던 값입니다. 시작하면 ${others}에도 전달하는 데 동의한 것으로 봅니다.`,
                        `When this pipeline was deployed, these went to ${nameOf(main)} only. To start is to agree that ${others} gets them too.`,
                      )
                    : t(
                        "이 파이프라인을 배포할 때는 없던 것입니다. 시작하면 동의한 것으로 봅니다.",
                        "None of this was there when the pipeline was deployed. To start is to agree to it.",
                      )}
                </p>
              </section>
            )}
            <div className="field" role="radiogroup" aria-label={t("어떤 방식으로 할까요?", "Which pipeline?")}>
              {t("어떤 방식으로 할까요?", "Which pipeline?")}
              <div className="picks">
                {shown.map((p) => (
                  <Way
                    key={p.id}
                    p={p}
                    on={p.id === id}
                    onPick={() => {
                      setId(p.id);
                      keep("start pipeline", p.id);
                    }}
                  />
                ))}
              </div>
              {shown.length < ready.length && (
                <button type="button" className="link" onClick={() => setEvery(true)}>
                  {t(`${ready.length - shown.length}개 더 보기`, `Show ${ready.length - shown.length} more`)}
                </button>
              )}
            </div>
            {!!unsaved?.length && (
              <div className="note wait row">
                <span className="grow">
                  {t(
                    `저장되지 않은 비밀값이 있습니다: ${names}. 이대로 시작하면 그 값을 쓰는 스텝에서 멈춥니다.`,
                    `Not saved yet: ${names}. If you start now, the run stops at the step that needs it.`,
                  )}
                </span>
                <Button small onClick={() => saveSecrets(unsaved)}>
                  {t("저장하러 가기", "Save them")}
                </Button>
              </div>
            )}
            {now?.alone && (
              <p className="note">
                {t(
                  "GitHub나 GitLab의 레포지토리에서는 위험이 낮은 변경이 사람 승인 없이 병합까지 갑니다. 파일이 적고 보호 경로, 의존성, 빌드 설정, 있던 테스트를 건드리지 않는 변경입니다. 늘 직접 승인하려면 팀 표준 개발을 고르세요.",
                  "In a repository on GitHub or GitLab, a change of low risk is merged without a person: one with few files, and none that is protected, brings in code of others, says how to build, or takes lines out of a test. Pick the team standard to approve every change yourself.",
                )}
              </p>
            )}
            <Labelled label={t("티켓이나 문서 주소", "Link to a ticket or document")}>
              <input type="text" value={link} placeholder="https://" onChange={(e) => setLink(e.target.value)} />
            </Labelled>
            <div className="row begin">
              <Button kind="pri" busy={busy} disabled={!able} onClick={begin}>
                {t("시작", "Start")}
              </Button>
              {missing ? (
                <button type="button" className="link why" onClick={missing.go}>
                  {missing.says}
                </button>
              ) : (
                <span className="sub">⌘ Enter</span>
              )}
            </div>
          </div>
        </div>
        <aside className="scroll ahead" aria-label={t("이렇게 진행됩니다", "What will happen")}>
          <h2>{t("이렇게 진행됩니다", "What will happen")}</h2>
          {full?.pipeline && <StepList steps={full.pipeline.steps} crew={crew} several={along.length > 0} />}
          {id && (
            <button type="button" className="link" onClick={() => go("pipelines", id)}>
              {t("지도로 보고 고치기", "See and change it on the map")}
            </button>
          )}
        </aside>
      </div>
    </div>
  );
}
