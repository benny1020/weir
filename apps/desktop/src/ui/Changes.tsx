import { openUrl } from "../lib/core";
import { type Part, partsOf } from "../lib/places";
import type { RunView } from "../lib/types";
import { t } from "../lib/words";

/** The pull requests of a run that changes several repositories, in the order in which they are merged. */
export function Changes({ v }: { v: RunView }) {
  const parts = partsOf(v);
  if (!parts.length) return null;
  const state = (p: Part): [string, string] =>
    p.merged
      ? ["ok", t("병합됨", "Merged")]
      : p.failed
        ? ["wait", t("검사 통과 전", "Checks not passed yet")]
        : p.passed !== undefined
          ? ["ok", t("검사 통과", "Checks passed")]
          : ["", t("열림", "Open")];
  return (
    <ol className="merges">
      {parts.map((p) => (
        <li key={p.id}>
          <b className="cut">{p.name}</b>
          {p.url ? (
            <>
              <button type="button" className="link" title={p.url} onClick={() => openUrl(p.url!)}>
                PR{p.number ? ` #${p.number}` : ""}
              </button>
              <span className={`chip ${state(p)[0]}`}>{state(p)[1]}</span>
            </>
          ) : (
            <span className="sub">{t("바뀐 것 없음, PR 없음", "Nothing changed, no pull request")}</span>
          )}
        </li>
      ))}
    </ol>
  );
}
