import { useEffect, useMemo, useState } from "react";
import { call, go, useAction, useCore, useKept } from "../lib/core";
import type { Json, Pipeline } from "../lib/types";
import { t } from "../lib/words";
import { useCrew } from "../lib/crew";
import { PipelineMap } from "../ui/Map";
import { Button, Empty, Labelled, Loading } from "../ui/parts";

/** Commands that a pipeline calls and a repository does not have. */
const lacking = (repositories: Json[] | undefined, id: string, needs: string[]) => {
  const now = repositories?.find((r) => r.id === id);
  return now ? needs.filter((c) => !now.repository?.commands?.[c]?.trim()) : [];
};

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
/** `repository.commands.test` and the like, as far as the steps call them. */
const calls = (p?: Pipeline) => [
  ...new Set(
    (p?.steps ?? []).flatMap((s) =>
      s.use === "core/command"
        ? [...String(s.with?.run ?? "").matchAll(/repository\.commands\.(\w+)/g)].map((m) => m[1])
        : [],
    ),
  ),
];

/** Whether a change of low risk goes all the way without a person. */
const passesAlone = (p?: Pipeline) =>
  !!p?.steps.some((s) => s.use.startsWith("github/merge")) &&
  !p.steps.some((s) => s.use === "core/approval" && s.seats !== "risk" && !s.when);
/** The one that was used last. For the first time it is the team standard. */
const LAST = "weir-pipeline";
const FIRST = "development";

export function StartPage({ pipeline }: { pipeline?: string }) {
  const { data } = useCore<Json[]>("pipelines.list"),
    crew = useCrew(),
    [busy, run] = useAction();
  const ready = useMemo(() => data?.filter((p) => p.number) ?? [], [data]);
  const [id, setId] = useState(pipeline ?? ""),
    [request, setRequest] = useKept("start request", ""),
    [done, setDone] = useState(""),
    [link, setLink] = useState(""),
    [repository, setRepository] = useKept("start repository", "");
  useEffect(() => {
    if (!ready.length || ready.some((p) => p.id === id)) return;
    const own = ready.filter((p) => !p.id.startsWith("demo")),
      last = localStorage.getItem(LAST);
    setId((own.find((p) => p.id === last) ?? own.find((p) => p.id === FIRST) ?? own[0] ?? ready[0]).id);
  }, [ready]);
  const { data: full } = useCore<{ pipeline: Pipeline }>(id ? "pipelines.get" : null, { id });
  const any = full?.pipeline?.repository === "any",
    needs = useMemo(() => calls(full?.pipeline), [full]);
  const { data: repositories } = useCore<Json[]>("repositories.list"),
    able = !!request.trim() && (!any || (!!repository && !lacking(repositories, repository, needs).length));
  const begin = () =>
    run(async () => {
      const r = await call("runs.start", {
        pipeline: id,
        repository: any ? repository : undefined,
        request: done.trim() ? `${request.trim()}\n\n${t("끝났다고 볼 기준", "Done when")}:\n${done.trim()}` : request,
        title: request.trim().split("\n")[0],
        inputs: link.trim() ? { link: link.trim() } : {},
      });
      setRequest("");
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
        <div className="scroll" style={{ flex: "1 1 460px", padding: "24px 26px 40px" }}>
          <div style={{ maxWidth: 560, margin: "0 auto", display: "flex", flexDirection: "column", gap: 20 }}>
            <Labelled label={t("어떤 방식으로 할까요?", "Which pipeline?")}>
              <select value={id} onChange={(e) => setId(e.target.value)}>
                {ready.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.repository && p.repository !== "any" ? `${p.repository}: ` : ""}
                    {p.name}
                  </option>
                ))}
              </select>
            </Labelled>
            {any && <PickRepository value={repository} onChange={setRepository} needs={needs} />}
            {passesAlone(full?.pipeline) && (
              <p className="note">
                {t(
                  "GitHub 레포지토리에서는 위험이 낮은 변경이 사람 승인 없이 병합까지 갑니다. 파일이 적고 보호 경로를 건드리지 않는 변경입니다. 늘 직접 승인하려면 팀 표준 개발을 고르세요.",
                  "In a GitHub repository, a change of low risk is merged without a person: one with few files and none in a protected path. Pick the team standard to approve every change yourself.",
                )}
              </p>
            )}
            <Labelled label={t("무엇이 바뀌면 좋겠나요?", "What should change?")}>
              <textarea
                rows={request.length > 300 ? 12 : 6}
                autoFocus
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
                rows={3}
                value={done}
                placeholder={t(
                  "예: 이유를 고르지 않으면 취소할 수 없다",
                  "For example: an order cannot be cancelled without a reason",
                )}
                onChange={(e) => setDone(e.target.value)}
              />
            </Labelled>
            <Labelled label={t("티켓이나 문서 주소", "Link to a ticket or document")}>
              <input type="text" value={link} placeholder="https://" onChange={(e) => setLink(e.target.value)} />
            </Labelled>
            <div className="row">
              <Button kind="pri" busy={busy} disabled={!able} onClick={begin}>
                {t("시작", "Start")}
              </Button>
              <span className="sub">⌘ Enter</span>
            </div>
          </div>
        </div>
        <div style={{ flex: "1.3 1 480px", minWidth: 0, borderLeft: "1px solid var(--line)", display: "flex" }}>
          {full?.pipeline && (
            <PipelineMap steps={full.pipeline.steps} triggers={[{ use: "core/manual" }]} crew={crew} />
          )}
        </div>
      </div>
    </div>
  );
}
