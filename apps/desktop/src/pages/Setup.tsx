import { useState } from "react";
import { startDemo } from "../App";
import { TOOLS } from "../lib/access";
import { call, go, refresh, useAction, useCore } from "../lib/core";
import type { Json } from "../lib/types";
import { setLanguage, t } from "../lib/words";
import { Icon } from "../ui/icons";
import { Button, Labelled, Seg } from "../ui/parts";

/** How a tool on this computer is doing: a colour, what to say, and a command when something has to be done. */
export function toolState(x?: Json): [kind: string, text: string, command?: string] {
  if (!x) return ["", t("확인하는 중", "Checking")];
  if (!x.installed) return ["bad", t("설치되어 있지 않습니다", "Not installed")];
  if (!x.signed_in) return ["wait", t("로그인이 필요합니다", "Needs a sign-in"), x.sign_in];
  if (x.old)
    return [
      "wait",
      t(
        `버전이 오래됐습니다 (${x.version}, 확인한 버전 ${x.tested})`,
        `Older than the tested version (${x.version}, tested ${x.tested})`,
      ),
      x.update,
    ];
  return ["ok", t(`로그인되어 있음, ${x.version}`, `Signed in, ${x.version}`)];
}

function ToolState({ name, state }: { name: string; state?: Json }) {
  const [kind, text, command] = toolState(state);
  return (
    <div className="row" style={{ padding: "11px 14px", alignItems: "flex-start" }}>
      <i className={`dot ${kind}`} style={{ marginTop: 6 }} />
      <div className="grow">
        <b style={{ fontWeight: 600 }}>{name}</b>
        <div className="sub">{text}</div>
        {command && (
          <div className="sub">
            {t("터미널에서 실행하세요: ", "Run in a terminal: ")}
            <code className="mono">{command}</code>
          </div>
        )}
      </div>
    </div>
  );
}

export function SetupPage({ first }: { first: boolean }) {
  const [name, setName] = useState(""),
    [provider, setProvider] = useState<"both" | "claude" | "openai">("both"),
    [lang, setLang] = useState<"ko" | "en">("ko"),
    [busy, run] = useAction();
  const { data } = useCore<Json[]>("connections.probe");
  const begin = async (demo: boolean) => {
    await run(async () => {
      await call("setup", { name: name.trim() || t("우리 팀", "Our team"), language: lang, provider });
      refresh();
      if (demo) await startDemo();
      else go("repositories");
    });
  };
  return (
    <div style={{ height: "100%", display: "grid", placeItems: "center", padding: 24 }} className="scroll">
      <div style={{ width: "min(560px, 100%)", display: "flex", flexDirection: "column", gap: 22 }}>
        <div className="row" style={{ gap: 14 }}>
          <span className="tile" style={{ width: 48, height: 48, borderRadius: 14, background: "var(--blue)" }}>
            <Icon name="logo" size={28} width={2.25} />
          </span>
          <div>
            <h1 style={{ fontSize: 24, fontWeight: 650, letterSpacing: "-.01em" }}>Weir</h1>
            <p style={{ color: "var(--ink2)" }}>
              {t(
                "에이전트가 일하고, 중요한 곳에서 사람이 결정합니다.",
                "Agents do the work. People decide where it matters.",
              )}
            </p>
          </div>
        </div>
        <div
          className="card"
          style={{ padding: 20, display: "flex", flexDirection: "column", gap: 16, background: "var(--panel)" }}
        >
          <div className="row wrap" style={{ gap: 16, alignItems: "flex-end" }}>
            <div className="grow">
              <Labelled label={t("팀 이름", "Team name")}>
                <input
                  type="text"
                  value={name}
                  placeholder={t("우리 팀", "Our team")}
                  onChange={(e) => setName(e.target.value)}
                />
              </Labelled>
            </div>
            <Seg
              label={t("언어", "Language")}
              value={lang}
              options={[
                ["ko", "한국어"],
                ["en", "English"],
              ]}
              onChange={(v) => {
                setLang(v);
                setLanguage(v);
              }}
            />
          </div>
          <div className="field">
            {t("무엇으로 일할까요?", "What should agents run on?")}
            <div>
              <Seg
                label={t("도구", "Tools")}
                value={provider}
                options={[
                  ["both", t("둘 다", "Both")],
                  ["claude", "Claude Code"],
                  ["openai", "Codex"],
                ]}
                onChange={setProvider}
              />
            </div>
            <small>
              {t(
                "둘 다 쓰면 만든 쪽과 검토하는 쪽이 서로 다른 회사의 모델이 됩니다. 나중에 에이전트마다 바꿀 수 있습니다.",
                "With both, one company's model reviews what the other one made. You can change this for each agent later.",
              )}
            </small>
          </div>
          <div className="card">
            {TOOLS.filter((x) => provider === "both" || x.provider === provider).map((x) => (
              <ToolState key={x.runner} name={x.name} state={data?.find((d) => d.runner === x.runner)} />
            ))}
          </div>
          <p className="sub">
            {t(
              "앱 로그인 대신 API 키나 사내 엔드포인트를 쓰려면 설정의 모델 연결에서 바꿉니다.",
              "To use an API key or your own endpoint instead of the app's sign-in, change it under Settings, Model connections.",
            )}
          </p>
        </div>
        <div className="row">
          <Button kind="pri" busy={busy} onClick={() => begin(false)}>
            {t("시작하기", "Get started")}
          </Button>
          <Button busy={busy} onClick={() => begin(true)} icon="play">
            {t("시연 먼저 보기", "See a demo first")}
          </Button>
          {!first && (
            <Button kind="ghost" onClick={() => go("inbox")}>
              {t("닫기", "Close")}
            </Button>
          )}
        </div>
        <p className="sub">
          {t(
            "시연은 준비된 답으로 전체 흐름을 보여 줍니다. 모델을 부르지 않아 비용이 들지 않습니다.",
            "The demo plays prepared answers through the whole flow. It calls no model and costs nothing.",
          )}
        </p>
      </div>
    </div>
  );
}
