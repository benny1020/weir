// The last look before a pipeline changes for everybody who uses it.
import { useEffect, useState } from "react";
import { call } from "../lib/core";
import { type Change, changesOf } from "../lib/pipelines";
import type { Json, Pipeline, Outside } from "../lib/types";
import { particle, t, with_ } from "../lib/words";
import { Button, Dialog } from "../ui/parts";

const KIND: Record<Change["kind"], [string, () => string]> = {
  new: ["ok", () => t("추가", "New")],
  gone: ["bad", () => t("빠짐", "Gone")],
  changed: ["wait", () => t("바뀜", "Changed")],
  moved: ["wait", () => t("바뀜", "Changed")],
  other: ["wait", () => t("바뀜", "Changed")],
};

/** What a pipeline does outside of its checkout: which secret goes where, what it runs and whom it calls. */
export function Reaches({ list }: { list: Outside[] }) {
  if (!list.length) return null;
  const words: Record<Outside["kind"], string> = {
    secret: t("비밀값", "Secret"),
    command: t("명령", "Command"),
    address: t("주소", "Address"),
    network: t("인터넷", "Internet"),
    file: t("파일", "File"),
  };
  return (
    <ul className="reaches">
      {list.map((r, i) => (
        <li key={i} className={r.new ? "new" : ""}>
          <span className={`chip ${r.new ? "wait" : ""}`}>{words[r.kind]}</span>
          <span className="grow">
            <span className="mono">{r.text}</span>
            {r.to && (
              <>
                {" "}
                <span className="sub">
                  {r.kind === "file" ? t("열어 둔 곳", "open for") : t("보내는 곳", "goes to")}
                </span>{" "}
                <span className="mono">{r.to}</span>
              </>
            )}
          </span>
          {(r.step ?? r.agent) && <span className="sub cut">{r.step ?? r.agent}</span>}
        </li>
      ))}
    </ul>
  );
}

/** Secrets that go somewhere they did not go before. Pressing the button below it means yes to that. */
export const Leaving = ({ list }: { list: Outside[] }) =>
  list.length > 0 && (
    <section className="sect">
      <h3>{t("비밀값이 새로 가는 곳", "Where secrets go that they did not go before")}</h3>
      <Reaches list={list} />
      <p className="sub">
        {t(
          "아는 곳인지 확인하세요. 계속하면 이 값이 그곳으로 갑니다.",
          "Make sure you know the place. If you go on, the value is sent there.",
        )}
      </p>
    </section>
  );

export function DeployDialog({
  number,
  before,
  now,
  reach,
  busy,
  onClose,
  onDeploy,
}: {
  /** The version that is in use, or nothing when this is the first. */
  number?: number;
  /** Its file. */
  before?: string;
  now: Pipeline;
  /** Secrets that go somewhere new. */
  reach: Outside[];
  busy: boolean;
  onClose: () => void;
  onDeploy: () => void;
}) {
  const [old, setOld] = useState<Pipeline | null>();
  useEffect(() => {
    if (!before) return setOld(null);
    let on = true;
    call<Json>("pipelines.check", { text: before }).then(
      (r) => on && setOld(r.pipeline),
      () => on && setOld(null),
    );
    return () => {
      on = false;
    };
  }, [before]);
  const next = `v${(number ?? 0) + 1}`,
    changes = old ? changesOf(old, now) : [];
  return (
    <Dialog title={t(`${next}${particle(next, "으로", "로")} 배포할까요?`, `Deploy ${next}?`)} onClose={onClose}>
      {!!number && (
        <>
          {changes.length > 0 && (
            <ul className="reaches">
              {changes.map((c, i) => (
                <li key={i}>
                  <span className={`chip ${KIND[c.kind][0]}`}>{KIND[c.kind][1]()}</span>
                  <span className="grow">{c.name}</span>
                </li>
              ))}
            </ul>
          )}
          {old !== undefined && !changes.length && (
            <p className="sub">
              {t("설명이나 주석만 바뀌었습니다.", "Only the description or comments have changed.")}
            </p>
          )}
        </>
      )}
      <Leaving list={reach} />
      <p className="sub">
        {t(
          "새로 시작하는 실행부터 적용됩니다. 진행 중인 실행은 시작할 때의 버전으로 끝까지 갑니다.",
          "Runs that start from now on use it. Those under way finish with the version they started with.",
        )}
      </p>
      <div className="row">
        <Button kind="pri" busy={busy} onClick={onDeploy}>
          {t(`${with_(next, "으로", "로")} 배포`, `Deploy ${next}`)}
        </Button>
        <Button kind="ghost" onClick={onClose}>
          {t("그만두기", "Cancel")}
        </Button>
      </div>
    </Dialog>
  );
}
