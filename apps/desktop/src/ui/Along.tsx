import { useEffect } from "react";
import { go, useCore } from "../lib/core";
import { lacking } from "../lib/repositories";
import type { Json } from "../lib/types";
import { t } from "../lib/words";
import { Button } from "./parts";

/** Repositories that have to change together with the one that the work is about, such as a library that it uses. */
export function Along({
  own,
  value,
  onChange,
  needs = [],
  problem,
}: {
  own: string;
  /** Their names in the order in which they are merged. One that is not chosen yet is empty. */
  value: string[];
  onChange: (ids: string[]) => void;
  /** Commands that the pipeline calls in each of them. */
  needs?: string[];
  /** Why they cannot go together. */
  problem?: string;
}) {
  const { data } = useCore<Json[]>("repositories.list"),
    list = data ?? [],
    name = (id: string): string => list.find((r) => r.id === id)?.repository?.name ?? id;
  const free = list.filter((r) => r.id !== own && r.id !== "demo-shop" && !value.includes(r.id)),
    chosen = value.filter(Boolean);
  // One that is gone, or that the work is about by now, goes without a word.
  useEffect(() => {
    if (!data) return;
    const left = value.filter((id) => !id || (id !== own && list.some((r) => r.id === id)));
    if (left.length < value.length) onChange(left);
  }, [data, own, value]);
  const more = (words: string) => (
    <div>
      <Button kind="ghost" small icon="plus" onClick={() => onChange([...value, ""])}>
        {words}
      </Button>
    </div>
  );
  if (!value.length)
    return free.length ? more(t("같이 고칠 레포지토리", "Another repository to change with it")) : null;
  const order = [...chosen, own].map(name);
  return (
    <div className="field along" role="group" aria-label={t("같이 고칠 레포지토리", "Repositories to change with it")}>
      {t("같이 고칠 레포지토리", "Repositories to change with it")}
      {value.map((id, i) => {
        const lacks = id ? lacking(data, id, needs) : [];
        return (
          <div key={i} className="col" style={{ gap: 8 }}>
            <div className="row">
              <select
                className="grow"
                aria-label={t("같이 고칠 레포지토리", "Repository to change with it")}
                value={id}
                onChange={(e) => onChange(value.map((x, j) => (j === i ? e.target.value : x)))}
              >
                <option value="">{t("레포지토리를 고르세요", "Choose a repository")}</option>
                {list
                  .filter((r) => r.id === id || free.includes(r))
                  .map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.repository?.name ?? r.id}
                    </option>
                  ))}
              </select>
              <Button
                kind="ghost"
                icon="x"
                name={id ? t(`${name(id)} 빼기`, `Remove ${name(id)}`) : t("빼기", "Remove")}
                onClick={() => onChange(value.filter((_, j) => j !== i))}
              />
            </div>
            {lacks.length > 0 && (
              <div className="note wait row">
                <span className="grow">
                  {t(
                    `${name(id)}에 ${lacks.join(", ")} 명령이 없습니다. 더해야 시작할 수 있습니다.`,
                    `${name(id)} has no ${lacks.join(", ")} command yet. Add it to start.`,
                  )}
                </span>
                <Button small onClick={() => go("repositories", id)}>
                  {t("더하기", "Add it")}
                </Button>
              </div>
            )}
          </div>
        );
      })}
      {problem && (
        <div className="note wait" role="alert">
          {problem}
        </div>
      )}
      {chosen.length > 0 && (
        <small>
          {t(
            `레포지토리마다 PR이 따로 생기고, ${order.join(", ")} 순서로 병합합니다. 제목은 모든 PR에, 요청과 계획은 ${name(own)}의 PR에만 적힙니다.`,
            `Each repository gets its own pull request. They are merged in this order: ${order.join(", ")}. The title is in all of them, the request and the plan only in the one of ${name(own)}.`,
          )}
        </small>
      )}
      {free.length > 0 && !value.includes("") && more(t("하나 더", "One more"))}
    </div>
  );
}
