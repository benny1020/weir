import { go, startDemo, toast, useCore } from "../lib/core";
import type { Json, RunView } from "../lib/types";
import { partsOf, placeOf, repositoryAt } from "../lib/places";
import { t } from "../lib/words";
import { Changes } from "./Changes";
import { Icon } from "./icons";
import { Button } from "./parts";

/** What a finished run has left behind, and what to do with it. */
export function Outcome({ v, onCode, link }: { v: RunView; onCode: () => void; link?: string }) {
  const { data: files } = useCore<{ path: string; added: number; removed: number }[]>(
      v.repository && v.run.branch ? "runs.diff" : null,
      {
        id: v.run.id,
        sha: `${v.change?.lines ?? ""}${v.run.status}`,
      },
    ),
    { data: repositories } = useCore<Json[]>("repositories.list");
  const demo = v.pipeline.id.startsWith("demo"),
    own = repositories?.some((r) => r.id !== "demo-shop"),
    sum = (k: "added" | "removed") => (files ?? []).reduce((n, f) => n + f[k], 0);
  const parts = partsOf(v),
    // How many files in each, without those where nothing has changed.
    changedIn = parts
      .map((p) => [p.name, (files ?? []).filter((f) => repositoryAt(v, placeOf(f.path).folder)?.id === p.id).length])
      .filter(([, n]) => n)
      .map((x) => x.join(" "));
  const copy = async () => {
    await navigator.clipboard.writeText(v.run.branch!);
    toast(t("브랜치 이름을 복사했습니다", "Copied the name of the branch"));
  };
  return (
    <section className="outcome" aria-label={t("결과", "What came out")}>
      <h3>
        <Icon name="check" size={16} width={2.5} />
        {t("끝났습니다", "Finished")}
      </h3>
      {!!files?.length && (
        <p>
          {t(`파일 ${files.length}개를 바꿨습니다.`, `${files.length} file${files.length > 1 ? "s" : ""} changed.`)}{" "}
          <b className="up">+{sum("added")}</b> <b className="down">−{sum("removed")}</b>
          {changedIn.length > 0 && <span className="sub"> ({changedIn.join(", ")})</span>}
        </p>
      )}
      <Changes v={v} />
      {v.run.branch && (
        <p className="sub">
          {t("브랜치", "Branch")} <code className="mono">{v.run.branch}</code>
        </p>
      )}
      <div className="row wrap">
        {!!files?.length && (
          <Button small kind={demo || link ? undefined : "pri"} icon="diff" onClick={onCode}>
            {t("바뀐 코드 보기", "See the code")}
          </Button>
        )}
        {v.run.branch && (
          <Button small icon="copy" onClick={copy}>
            {t("브랜치 이름 복사", "Copy the branch")}
          </Button>
        )}
      </div>
      {demo && (
        <div className="next">
          <p>
            {t(
              "여기까지가 시연입니다. 이제 여러분의 코드로 해 보세요.",
              "That was the demo. Now try it with code of your own.",
            )}
          </p>
          <Button small kind="pri" onClick={() => (own ? go("start") : go("repositories"))}>
            {own ? t("새 업무 시작", "Start work") : t("내 레포지토리로 시작하기", "Start with my repository")}
          </Button>
          <Button small kind="ghost" onClick={() => startDemo()}>
            {t("시연 다시 보기", "See it again")}
          </Button>
        </div>
      )}
    </section>
  );
}
