// Settings, Model connections: how the agents of each tool get to their model.
import { useState } from "react";
import { LOGIN, TOOLS, type ToolInfo } from "../lib/access";
import { call, refresh, toast, useAction, useCore, wrong } from "../lib/core";
import { freeId, slug } from "../lib/edit";
import { explain, said } from "../lib/said";
import type { Json } from "../lib/types";
import { t, with_ } from "../lib/words";
import { Button, Dialog, Labelled, Lines } from "../ui/parts";
import { toolState } from "./Setup";

interface Saved {
  connection: Json;
  has_key: boolean;
  /** Every agent of this provider that has not chosen for itself goes this way. */
  used: boolean;
}

export function Connections() {
  const { data: tools } = useCore<Json[]>("connections.probe"),
    { data: saved } = useCore<Saved[]>("connections.list"),
    [edit, setEdit] = useState<{ tool: ToolInfo; old?: Json }>();
  return (
    <>
      <p className="sub">
        {t(
          "에이전트가 모델에 가는 길을 고릅니다. 바꾸면 다음 일부터 바로 적용되고, 파이프라인은 그대로입니다. 에이전트마다 따로 정할 수도 있습니다.",
          "How agents get to their model. A change holds from the next piece of work on, and pipelines stay as they are. An agent can also choose for itself.",
        )}
      </p>
      {TOOLS.map((tool) => (
        <Ways
          key={tool.provider}
          tool={tool}
          state={tools?.find((x) => x.runner === tool.runner)}
          saved={saved?.filter((c) => c.connection.provider === tool.provider)}
          onEdit={(old) => setEdit({ tool, old })}
        />
      ))}
      {edit && (
        <KeyDialog
          tool={edit.tool}
          old={edit.old}
          taken={saved?.map((c) => c.connection.id) ?? []}
          onClose={() => setEdit(undefined)}
        />
      )}
    </>
  );
}

/** The ways of one tool. Exactly one of them is in use. */
function Ways({
  tool,
  state,
  saved,
  onEdit,
}: {
  tool: ToolInfo;
  state?: Json;
  saved?: Saved[];
  onEdit: (old?: Json) => void;
}) {
  const [busy, run] = useAction(),
    [dot, words, command] = toolState(state),
    now = saved?.find((c) => c.used)?.connection.id ?? LOGIN;
  const use = (id: string, name: string) =>
    run(async () => {
      await call("connections.use", { provider: tool.provider, id });
      refresh("connections.");
      toast(
        t(`${tool.name} 에이전트가 이제 ${with_(name, "으로", "로")} 일합니다`, `${tool.name} agents now use ${name}`),
      );
    });
  return (
    <section className="sect" aria-label={tool.name}>
      <div className="row">
        <h3 className="h3 grow">{tool.name}</h3>
        <Button small icon="plus" onClick={() => onEdit()}>
          {t("API 키 추가", "Add an API key")}
        </Button>
      </div>
      <div className="card ways" role="radiogroup" aria-label={t(`${tool.name} 접속 방식`, `Access for ${tool.name}`)}>
        <Choice
          name={tool.provider}
          title={t("앱 로그인", "The app's sign-in")}
          line={
            <>
              <i className={`dot ${dot}`} /> {words}
            </>
          }
          more={command && <Terminal command={command} />}
          checked={now === LOGIN}
          disabled={busy}
          onUse={() => use(LOGIN, t("앱 로그인", "the app's sign-in"))}
          test={state?.installed ? { tool } : undefined}
        />
        {saved?.map(({ connection: c, has_key }) => (
          <Choice
            key={c.id}
            name={tool.provider}
            title={c.name}
            line={
              <>
                {t("API 키, ", "API key, ")}
                {c.base_url ? <span className="mono">{c.base_url}</span> : t("공식 API", "official API")}
              </>
            }
            more={!has_key && <span className="chip wait">{t("키 없음", "No key")}</span>}
            checked={now === c.id}
            disabled={busy || !has_key}
            onUse={() => use(c.id, c.name)}
            test={has_key ? { tool, connection: c.id } : undefined}
            onEdit={() => onEdit(c)}
          />
        ))}
      </div>
    </section>
  );
}

function Choice({
  name,
  title,
  line,
  more,
  checked,
  disabled,
  onUse,
  test,
  onEdit,
}: {
  name: string;
  title: string;
  line: React.ReactNode;
  more?: React.ReactNode;
  checked: boolean;
  disabled: boolean;
  onUse: () => void;
  test?: { tool: ToolInfo; connection?: string };
  onEdit?: () => void;
}) {
  const [busy, run] = useAction(),
    [result, setResult] = useState<Json>();
  const ask = () =>
    run(async () => {
      setResult(undefined);
      const { tool, connection } = test!;
      setResult(await call("connections.test", { runner: tool.runner, model: tool.models[0], connection }));
    });
  return (
    <div className={checked ? "way on" : "way"}>
      <label>
        <input type="radio" name={name} checked={checked} disabled={disabled && !checked} onChange={onUse} />
        <span className="grow">
          <b>{title}</b>
          <span className="sub cut">{line}</span>
        </span>
      </label>
      {onEdit && (
        <Button small kind="ghost" onClick={onEdit}>
          {t("고치기", "Edit")}
        </Button>
      )}
      <Button
        small
        busy={busy}
        disabled={!test}
        title={t("모델에 짧게 물어봅니다. 비용이 조금 듭니다", "Asks the model something short. It costs a little")}
        onClick={ask}
      >
        {t("연결 확인", "Test")}
      </Button>
      {(more || busy || result) && (
        <div className="under">
          {more}
          {busy && <span className="sub">{t("모델에 짧게 물어보는 중", "Asking the model something short")}</span>}
          {result?.ok && <span className="chip ok">{t("답이 왔습니다", "It answered")}</span>}
          {result && !result.ok && (
            <div className="note bad" style={{ overflowWrap: "anywhere" }}>
              {({
                "sign-in": t("로그인이나 키를 받아 주지 않습니다. ", "The sign-in or the key is not accepted. "),
                model: t("이 모델을 쓸 수 없습니다. ", "This model cannot be used. "),
                quota: t("사용 한도를 다 썼습니다. ", "The limit is used up. "),
              }[result.kind as string] ?? "") + said(result.error)}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

const Terminal = ({ command }: { command: string }) => (
  <span className="sub">
    {t("터미널에서 실행하세요: ", "Run in a terminal: ")}
    <code className="mono">{command}</code>
  </span>
);

function KeyDialog({
  tool,
  old,
  taken,
  onClose,
}: {
  tool: ToolInfo;
  old?: Json;
  taken: string[];
  onClose: () => void;
}) {
  const [c, setC] = useState<Json>(old ?? { name: "", provider: tool.provider, base_url: "", models: {} }),
    [key, setKey] = useState(""),
    [bad, setBad] = useState(""),
    // Only the address can be wrong in a way that is seen before it is used.
    [busy, run] = useAction((e) => (/address/.test(e.message) ? setBad(e.message) : wrong(e))),
    set = (k: string, v: Json) => {
      setC({ ...c, [k]: v });
      setBad("");
    };
  const save = (use: boolean) =>
    run(async () => {
      const id = old?.id ?? freeId([...taken, LOGIN], slug(c.name) || tool.provider);
      await call("connections.save", { connection: { ...c, id }, key: key || undefined });
      if (use) await call("connections.use", { provider: tool.provider, id });
      refresh("connections.");
      toast(
        use
          ? t(
              `${tool.name} 에이전트가 이제 ${with_(c.name, "으로", "로")} 일합니다`,
              `${tool.name} agents now use ${c.name}`,
            )
          : t("저장했습니다", "Saved"),
      );
      onClose();
    });
  return (
    <Dialog title={old ? c.name : t(`${tool.name}에 API 키 추가`, `Add an API key for ${tool.name}`)} onClose={onClose}>
      <Labelled label={t("이름", "Name")}>
        <input
          type="text"
          value={c.name}
          placeholder={t("사내 게이트웨이", "Company gateway")}
          onChange={(e) => set("name", e.target.value)}
        />
      </Labelled>
      <Labelled
        label={t("API 키", "API key")}
        help={t(
          "이 컴퓨터의 키체인에만 저장합니다. 파일, 로그, 내보내기에는 들어가지 않고, 에이전트가 부른 명령에서도 보이지 않습니다.",
          "Kept only in this computer's keychain. It never goes into files, logs or exports, and commands run by agents cannot see it.",
        )}
      >
        <input
          type="password"
          autoComplete="off"
          value={key}
          placeholder={old ? t("그대로 두려면 비워 두세요", "Leave empty to keep it") : ""}
          onChange={(e) => setKey(e.target.value)}
        />
      </Labelled>
      <Labelled
        label={t("엔드포인트 주소", "Endpoint")}
        help={t("비우면 공식 API", "The official API when empty")}
        error={bad && explain(bad).text}
      >
        <input
          type="text"
          className="mono"
          value={c.base_url ?? ""}
          placeholder={tool.provider === "claude" ? "https://llm.example.com/anthropic" : "https://llm.example.com/v1"}
          onChange={(e) => set("base_url", e.target.value.trim())}
        />
      </Labelled>
      <Labelled
        label={t("모델 이름이 다르면", "If models have other names there")}
        help={t("한 줄에 하나씩, 원래 이름=그곳의 이름", "One on each line: usual name=name there")}
      >
        <Lines
          mono
          value={Object.entries(c.models ?? {}).map(([a, b]) => `${a}=${b}`)}
          placeholder={`${tool.models[0]}=company-model`}
          onSave={(v) =>
            set(
              "models",
              Object.fromEntries(
                v.map((x) => [x.split("=")[0].trim(), x.split("=").slice(1).join("=").trim()]).filter(([, b]) => b),
              ),
            )
          }
        />
      </Labelled>
      {/* Codex does not say what a call costs, so a limit there would hold nothing back. */}
      {tool.provider === "claude" && (
        <Labelled label={t("한 달 상한 (USD)", "Monthly limit (USD)")}>
          <input
            type="number"
            value={c.monthly_usd ?? ""}
            onChange={(e) => set("monthly_usd", e.target.value ? Number(e.target.value) : undefined)}
          />
        </Labelled>
      )}
      <div className="row wrap">
        {old ? (
          <Button kind="pri" busy={busy} disabled={!c.name.trim()} onClick={() => save(false)}>
            {t("저장", "Save")}
          </Button>
        ) : (
          <>
            <Button kind="pri" busy={busy} disabled={!c.name.trim() || !key.trim()} onClick={() => save(true)}>
              {t("저장하고 이걸로 일하기", "Save and use it")}
            </Button>
            <Button busy={busy} disabled={!c.name.trim() || !key.trim()} onClick={() => save(false)}>
              {t("저장만", "Only save")}
            </Button>
          </>
        )}
        <span className="grow" />
        {old && (
          <Button
            kind="ghost"
            className="bad"
            busy={busy}
            onClick={() =>
              run(async () => {
                await call("connections.delete", { id: old.id });
                refresh("connections.");
                onClose();
              })
            }
          >
            {t("지우기", "Delete")}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
