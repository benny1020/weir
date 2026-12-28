import { useEffect, useMemo, useState } from "react";
import { call, go, useAction, useCore, useKept } from "../lib/core";
import type { Json, Pipeline } from "../lib/types";
import { t } from "../lib/words";
import { useCrew } from "../lib/crew";
import { PipelineMap } from "../ui/Map";
import { Button, Empty, Labelled, Loading } from "../ui/parts";

export function StartPage({ pipeline }: { pipeline?: string }) {
  const { data } = useCore<Json[]>("pipelines.list"),
    crew = useCrew(),
    [busy, run] = useAction();
  const ready = useMemo(() => data?.filter((p) => p.number) ?? [], [data]);
  const [id, setId] = useState(pipeline ?? ""),
    [request, setRequest] = useKept("start request", ""),
    [done, setDone] = useState(""),
    [link, setLink] = useState("");
  useEffect(() => {
    if (!ready.some((p) => p.id === id) && ready.length) setId(ready.find((p) => p.id !== "demo")?.id ?? ready[0].id);
  }, [ready]);
  const { data: full } = useCore<{ pipeline: Pipeline }>(id ? "pipelines.get" : null, { id });
  const begin = () =>
    run(async () => {
      const r = await call("runs.start", {
        pipeline: id,
        request: done.trim() ? `${request.trim()}\n\n${t("끝났다고 볼 기준", "Done when")}:\n${done.trim()}` : request,
        title: request.trim().split("\n")[0],
        inputs: link.trim() ? { link: link.trim() } : {},
      });
      setRequest("");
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
            <Labelled label={t("어디에서 할까요?", "Where?")}>
              <select value={id} onChange={(e) => setId(e.target.value)}>
                {ready.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.repository ? `${p.repository}: ` : ""}
                    {p.name}
                  </option>
                ))}
              </select>
            </Labelled>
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
                  if ((e.metaKey || e.ctrlKey) && e.key === "Enter" && request.trim()) void begin();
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
              <Button kind="pri" busy={busy} disabled={!request.trim()} onClick={begin}>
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
