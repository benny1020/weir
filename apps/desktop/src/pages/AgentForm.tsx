// One agent: what it is told, what it reads, and what Weir holds it to. Everything else has a good default and is
// folded away.
import { useEffect, useMemo, useState } from "react";
import { LOGIN, TOOLS, toolOf } from "../lib/access";
import { call, forget, go, refresh, saveText, toast, useAction, useCore, useKept, wrong } from "../lib/core";
import { modelWord } from "../lib/crew";
import { setPath } from "../lib/edit";
import type { Agent, AgentInfo, Issue, Json } from "../lib/types";
import { said } from "../lib/said";
import { count, t, with_ } from "../lib/words";
import { Icon } from "../ui/icons";
import { Button, Labelled, Lines, Loading, Seg, Switch, Text } from "../ui/parts";

export type Saved = { info: AgentInfo; version: number };
type Set = (path: string | string[], v: Json) => void;
/** A copy with one value in it changed. */
const withValue = <T extends object>(o: T, [k, ...rest]: string[], v: Json): T => ({
  ...o,
  [k]: rest.length ? withValue((o as Json)[k] ?? {}, rest, v) : (v ?? undefined),
});

export function AgentForm({
  info,
  version,
  text0,
  onVersion,
  onSaved,
}: {
  info: AgentInfo;
  version: number;
  text0: string;
  onVersion: (v: number) => void;
  onSaved: (s: Saved) => void;
}) {
  const draft = `agent ${info.id}@${version}`;
  const [text, setText] = useKept(draft, text0),
    [look, setLook] = useState<{ agent: Agent | null; issues: Issue[] }>({
      agent: info.version === version ? info.agent : null,
      issues: [],
    }),
    [tab, setTab] = useState<"form" | "yaml">("form"),
    [busy, run] = useAction();
  const { data: rules } = useCore<Json[]>("rules.list");
  useEffect(() => {
    // An answer that comes late is about an older text, and must not take back what was pressed since.
    let old = false;
    const timer = setTimeout(async () => {
      const r = await call("agents.check", { text });
      if (!old) setLook((l) => ({ agent: r.agent ?? l.agent, issues: r.issues }));
    }, 150);
    return () => {
      old = true;
      clearTimeout(timer);
    };
  }, [text]);
  const a = look.agent;
  const set: Set = (at, v) => {
    const path = Array.isArray(at) ? at : [at];
    try {
      setText(setPath(text, path, v));
      // At once, and not only when the file has been checked: the next press builds on this one.
      setLook((l) => ({ ...l, agent: l.agent && withValue(l.agent, path, v) }));
    } catch (e) {
      wrong(e as Error);
    }
  };
  useEffect(() => {
    // Back to what is saved: nothing is left to be remembered.
    if (text === text0) forget(draft);
  }, [text]);
  const changed = text !== text0,
    bad = look.issues.some((i) => i.error);
  const save = () =>
    run(async () => {
      const r = await call("agents.save", { id: info.id, text });
      forget(draft);
      refresh("agents.", "pipelines.");
      if (info.used.length && r.version !== version) onSaved({ info, version: r.version });
      else toast(t(`${with_(`v${r.version}`, "으로", "로")} 저장했습니다`, `Saved as v${r.version}`));
    });
  if (!a)
    return look.issues.length ? (
      <div className="grow" style={{ display: "flex", flexDirection: "column" }}>
        <RawYaml text={text} onChange={setText} issues={look.issues} />
      </div>
    ) : (
      <Loading />
    );
  const h = a.harness ?? {};
  return (
    <>
      <div className="grow" style={{ display: "flex", flexDirection: "column", minWidth: 0 }}>
        <div className="agent-top">
          <div className="row" style={{ gap: 13 }}>
            <span className="tile" style={{ background: a.color || "var(--blue)" }}>
              {a.name[0]}
            </span>
            <div className="grow">
              <div className="quiet name">
                <Text
                  aria-label={t("에이전트 이름", "Name of the agent")}
                  value={a.name}
                  onSave={(v) => v.trim() && set("name", v.trim())}
                />
              </div>
              <div className="quiet">
                <Text
                  aria-label={t("한 줄 설명", "In one line")}
                  value={a.description ?? ""}
                  placeholder={t("한 줄 설명을 적으세요", "Say in one line what it does")}
                  onSave={(v) => set("description", v)}
                />
              </div>
            </div>
          </div>
          <div className="row wrap">
            <ModelPick a={a} text={text} onText={setText} />
            <select
              aria-label={t("버전", "Version")}
              style={{ width: 84 }}
              value={version}
              onChange={(e) => onVersion(Number(e.target.value))}
            >
              {[...info.versions].reverse().map((v) => (
                <option key={v} value={v}>
                  v{v}
                </option>
              ))}
            </select>
            <span className="grow" />
            <Seg
              label={t("보기", "View")}
              value={tab}
              onChange={setTab}
              options={[
                ["form", t("설정", "Settings")],
                ["yaml", "YAML"],
              ]}
            />
          </div>
        </div>
        {tab === "yaml" ? (
          <RawYaml text={text} onChange={setText} issues={look.issues} name={`${info.id}.yml`} />
        ) : (
          <div
            className="scroll grow"
            style={{ padding: "18px 22px 30px", display: "flex", flexDirection: "column", gap: 28 }}
          >
            {look.issues.map((i, k) => (
              <div key={k} className={`note ${i.error ? "bad" : "wait"}`}>
                {said(i.message)}
              </div>
            ))}
            <section className="sect">
              <h3>{t("지침", "Instructions")}</h3>
              <Text
                area
                rows={11}
                aria-label={t("지침", "Instructions")}
                value={a.instructions ?? ""}
                onSave={(v) => set("instructions", v.trimEnd() + (v.trim() ? "\n" : ""))}
              />
            </section>
            <ContextList list={a.context ?? []} rules={rules ?? []} onChange={(v) => set("context", v)} />
            <section className="sect" aria-label={t("하네스", "Harness")}>
              <h3>{t("하네스", "Harness")}</h3>
              <p className="sub" style={{ marginTop: -6 }}>
                {t(
                  "Weir가 직접 확인합니다. 어긋나면 에이전트에게 돌려주고, 지켜야 끝납니다.",
                  "Weir checks this itself. What does not hold goes back to the agent, and it is not done before.",
                )}
              </p>
              <Checks
                list={(h.checks ?? []).map((c) => (typeof c === "string" ? { run: c } : c))}
                onChange={(v) => set(["harness", "checks"], v)}
              />
              <div className="two-up">
                <Labelled
                  label={t("건드리면 안 되는 경로", "Paths it may not touch")}
                  help={t("한 줄에 하나씩", "One on each line")}
                >
                  <Lines
                    mono
                    value={h.deny_paths ?? []}
                    placeholder=".github/**"
                    onSave={(v) => set(["harness", "deny_paths"], v)}
                  />
                </Labelled>
                <Labelled
                  label={t("이 경로만 바꿀 수 있음", "May change only these paths")}
                  help={t("비우면 어디든", "Anywhere when empty")}
                >
                  <Lines
                    mono
                    value={h.allow_paths ?? []}
                    placeholder="src/**"
                    onSave={(v) => set(["harness", "allow_paths"], v)}
                  />
                </Labelled>
              </div>
            </section>
            <More a={a} set={set} />
          </div>
        )}
        <div className="row" style={{ padding: "11px 22px", borderTop: "1px solid var(--line)" }}>
          <span className="sub grow">
            {info.used.length
              ? t(
                  `저장하면 새 버전이 됩니다. 지금 쓰는 스텝 ${info.used.length}곳은 올릴 때까지 그대로입니다.`,
                  `Saving makes a new version. The ${info.used.length} steps that use this one stay as they are until you move them.`,
                )
              : t("저장하면 새 버전이 됩니다.", "Saving makes a new version.")}
          </span>
          {changed && (
            <Button
              kind="ghost"
              onClick={() => {
                setText(text0);
                forget(draft);
              }}
            >
              {t("되돌리기", "Discard")}
            </Button>
          )}
          <Button kind="pri" busy={busy} disabled={!changed || bad} onClick={save}>
            {changed ? t(`v${info.version + 1} 저장`, `Save v${info.version + 1}`) : t("저장됨", "Saved")}
          </Button>
        </div>
      </div>
      <Beside text={text} info={info} />
    </>
  );
}

/** The model decides which tool runs it, so there is one thing to choose. */
function ModelPick({ a, text, onText }: { a: Agent; text: string; onText: (text: string) => void }) {
  const [typing, setTyping] = useState(false),
    { data: ext } = useCore<Json>("extensions.list");
  const own = (ext?.extensions ?? []).flatMap((x: Json) => x.entries.filter((e: Json) => e.kind === "runner")),
    tool = toolOf(a.runner),
    now = `${a.runner} ${a.model ?? ""}`;
  const pick = (runner: string, model: string) => {
    let x = setPath(setPath(text, ["runner"], runner), ["model"], model || null);
    // A connection belongs to one tool.
    if (runner !== a.runner) x = setPath(x, ["connection"], null);
    onText(x);
  };
  if (typing)
    return (
      <div style={{ width: 190 }}>
        <Text
          mono
          whole
          autoFocus
          aria-label={t("모델 ID", "Model ID")}
          value={a.model ?? ""}
          placeholder="claude-opus-5-6"
          onSave={(v) => {
            setTyping(false);
            if (v) pick(/^(gpt|o\d)/.test(v) ? "codex" : tool ? "claude-code" : a.runner, v);
          }}
        />
      </div>
    );
  return (
    <select
      aria-label={t("모델", "Model")}
      style={{ width: 190 }}
      value={now}
      onChange={(e) => {
        if (e.target.value === "+") return setTyping(true);
        const at = e.target.value.indexOf(" ");
        pick(e.target.value.slice(0, at), e.target.value.slice(at + 1));
      }}
    >
      {TOOLS.map((x) => (
        <optgroup key={x.runner} label={x.name}>
          {[...new Set([...x.models, ...(x === tool && a.model ? [a.model] : [])])].map((m) => (
            <option key={m} value={`${x.runner} ${m}`}>
              {modelWord(m)}
            </option>
          ))}
          {x === tool && !a.model && <option value={now}>{t("기본 모델", "Default model")}</option>}
        </optgroup>
      ))}
      {!tool && <option value={now}>{a.runner === "demo" ? t("시연", "Demo") : a.model || a.runner}</option>}
      {own
        .filter((e: Json) => e.use !== a.runner)
        .map((e: Json) => (
          <option key={e.use} value={`${e.use} `}>
            {e.title || e.id} ({t("시험 단계", "experimental")})
          </option>
        ))}
      <option value="+">{t("직접 입력", "Type another")}</option>
    </select>
  );
}

const REPOSITORY = [
  ["test", () => t("테스트", "Tests")],
  ["lint", () => t("린트", "Lint")],
  ["build", () => t("빌드", "Build")],
] as const;
const commandOf = (k: string) => `\${{ repository.commands.${k} }}`;

/** The repository's own commands are switched on and off. Any other one is typed in. */
function Checks({ list, onChange }: { list: { name?: string; run: string }[]; onChange: (v: Json) => void }) {
  const others = list.filter((c) => !REPOSITORY.some(([k]) => c.run.trim() === commandOf(k)));
  return (
    <div className="field">
      {t("통과해야 끝남", "Has to pass")}
      <div className="row wrap" style={{ gap: 6 }}>
        {REPOSITORY.map(([k, name]) => {
          const on = list.some((c) => c.run.trim() === commandOf(k));
          return (
            <button
              type="button"
              key={k}
              className={`chip pressable ${on ? "run" : ""}`}
              aria-pressed={on}
              onClick={() =>
                onChange(
                  on
                    ? list.filter((c) => c.run.trim() !== commandOf(k))
                    : [...list, { name: name(), run: commandOf(k) }],
                )
              }
            >
              {on && <Icon name="check" size={13} width={2.5} />}
              {name()}
            </button>
          );
        })}
        <Button small icon="plus" onClick={() => onChange([...list, { run: "./scripts/check.sh" }])}>
          {t("다른 명령", "Another command")}
        </Button>
      </div>
      {others.map((c, i) => (
        <div key={i} className="row">
          <div className="grow">
            <Text
              mono
              aria-label={c.name || t("명령", "Command")}
              value={c.run}
              onSave={(v) =>
                onChange(v ? list.map((x) => (x === c ? { ...x, run: v } : x)) : list.filter((x) => x !== c))
              }
            />
          </div>
          <Button
            kind="ghost"
            icon="x"
            name={t("빼기", "Remove")}
            onClick={() => onChange(list.filter((x) => x !== c))}
          />
        </div>
      ))}
    </div>
  );
}

function ContextList({ list, rules, onChange }: { list: Json[]; rules: Json[]; onChange: (v: Json[]) => void }) {
  const [kind, setKind] = useState<"" | "text" | "file" | "url">(""),
    [name, setName] = useState(""),
    [value, setValue] = useState("");
  const add = () => {
    onChange([...list, kind === "file" && !name ? value.trim() : { name, [kind]: value.trim() }]);
    setKind("");
    setName("");
    setValue("");
  };
  return (
    <section className="sect">
      <div className="row">
        <h3 className="h3 grow">{t("컨텍스트", "Context")}</h3>
        {!kind && (
          <Button small icon="plus" onClick={() => setKind("text")}>
            {t("더하기", "Add")}
          </Button>
        )}
      </div>
      {list.length > 0 && (
        <div className="card">
          {list.map((c, i) => {
            const o = typeof c === "string" ? { file: c } : c;
            return (
              <div key={i} className="row" style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
                <Icon name={o.url ? "link" : o.file ? "file" : "msg"} size={15} />
                <span className="grow cut">{o.name || o.file || o.url}</span>
                <span className="sub">
                  {o.url ? t("웹 주소", "Address") : o.file ? t("파일", "File") : t("직접 쓴 글", "Text")}
                </span>
                <Button
                  small
                  kind="ghost"
                  icon="x"
                  name={t("빼기", "Remove")}
                  onClick={() => onChange(list.filter((_, j) => j !== i))}
                />
              </div>
            );
          })}
        </div>
      )}
      {!list.length && !kind && (
        <p className="sub">
          {t(
            "용어집, 코드 규칙, 예시처럼 늘 알고 있어야 할 것을 넣으세요. 레포지토리마다 다른 규칙은 레포지토리 설정에 둡니다.",
            "Glossaries, conventions, examples: whatever it should always know. Rules that differ by repository belong in the repository settings.",
          )}
        </p>
      )}
      {kind && (
        <div className="card col" style={{ padding: 14 }}>
          <Seg
            label={t("종류", "Kind")}
            value={kind}
            onChange={setKind}
            options={[
              ["text", t("직접 쓰기", "Write it")],
              ["file", t("파일", "File")],
              ["url", t("웹 주소", "Address")],
            ]}
          />
          {kind !== "file" && (
            <Labelled label={t("이름", "Name")}>
              <input type="text" value={name} onChange={(e) => setName(e.target.value)} />
            </Labelled>
          )}
          {kind === "text" ? (
            <Labelled label={t("내용", "Text")}>
              <textarea rows={5} value={value} onChange={(e) => setValue(e.target.value)} />
            </Labelled>
          ) : kind === "file" ? (
            <Labelled
              label={t("파일", "File")}
              help={t(
                "설정 폴더의 규칙 문서나, 레포지토리 안의 경로. 레포지토리 파일은 기준 브랜치에서 읽습니다.",
                "A rule document, or a path in the repository. Repository files are read from the base branch.",
              )}
            >
              <input
                type="text"
                className="mono"
                list="rule-files"
                value={value}
                placeholder="docs/glossary.md"
                onChange={(e) => setValue(e.target.value)}
              />
              <datalist id="rule-files">
                {rules.map((r) => (
                  <option key={r.file} value={r.file} />
                ))}
              </datalist>
            </Labelled>
          ) : (
            <Labelled
              label={t("주소", "Address")}
              help={t(
                "실행할 때마다 읽고, 지시가 아닌 자료로 다룹니다.",
                "Read at every run, and treated as material, not as instructions.",
              )}
            >
              <input
                type="text"
                className="mono"
                value={value}
                placeholder="https://"
                onChange={(e) => setValue(e.target.value)}
              />
            </Labelled>
          )}
          <div className="row">
            <Button
              small
              kind="pri"
              disabled={!value.trim() || (kind === "url" && !value.startsWith("https://"))}
              onClick={add}
            >
              {t("넣기", "Add")}
            </Button>
            <Button small kind="ghost" onClick={() => setKind("")}>
              {t("그만두기", "Cancel")}
            </Button>
          </div>
        </div>
      )}
    </section>
  );
}

const EFFORTS = () =>
  [
    ["low", t("낮음", "Low")],
    ["medium", t("보통", "Medium")],
    ["high", t("높음", "High")],
    ["xhigh", t("매우 높음", "Very high")],
    ["max", t("최대", "Max")],
  ] as [string, string][];
const PARTS = () =>
  [
    ["conclusion", t("결론", "Conclusion")],
    ["body", t("본문", "Body")],
    ["risks", t("위험", "Risks")],
    ["checks", t("확인한 것", "Checks")],
    ["files", t("파일", "Files")],
    ["decisions", t("정할 것", "Choices")],
    ["verdict", t("판정", "Verdict")],
  ] as [string, string][];

/** What differs from the defaults, so that nothing folded away is a surprise. */
function inShort(a: Agent): string {
  const h = a.harness ?? {},
    n = (x?: unknown[] | Record<string, unknown>) => (x ? Object.keys(x).length : 0);
  return [
    a.effort && a.effort !== "medium" && t(`추론 ${word(EFFORTS(), a.effort)}`, `Effort ${word(EFFORTS(), a.effort)}`),
    a.connection && t("모델 연결 따로 정함", "Its own model connection"),
    h.max_files && t(`파일 ${h.max_files}개까지`, `Up to ${h.max_files} files`),
    h.max_lines && t(`${h.max_lines}줄까지`, `Up to ${h.max_lines} lines`),
    n(h.before) > 0 && t("시작 전 명령", "Commands first"),
    h.network && t("인터넷 허용", "Internet allowed"),
    n(a.mcp) > 0 && `MCP ${Object.keys(a.mcp!).join(", ")}`,
    n(a.tools) > 0 && t(`도구 ${n(a.tools)}개 더`, `${n(a.tools)} more tools`),
    a.limits?.minutes && t(`${a.limits.minutes}분까지`, `Up to ${a.limits.minutes} min`),
    a.limits?.cost_usd && `$${a.limits.cost_usd}`,
  ]
    .filter(Boolean)
    .join(", ");
}
const word = (list: [string, string][], k: string) => list.find((x) => x[0] === k)?.[1] ?? k;

function More({ a, set }: { a: Agent; set: Set }) {
  const { data: conns } = useCore<Json[]>("connections.list"),
    { data: secrets } = useCore<string[]>("secrets.list"),
    [open, setOpen] = useState(false),
    h = a.harness ?? {},
    tool = toolOf(a.runner),
    keys = conns?.filter((c) => c.connection.provider === tool?.provider) ?? [],
    login = t("앱 로그인", "The app's sign-in"),
    short = inShort(a);
  return (
    <details className="more" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>
        <b>{t("세부 설정", "More settings")}</b>
        <span className="sub cut">{short || t("모두 기본값", "All as they come")}</span>
      </summary>
      {open && (
        <div className="col" style={{ gap: 26, paddingTop: 18 }}>
          {tool && (
            <section className="sect">
              <h3>{t("모델", "Model")}</h3>
              <div className="row wrap" style={{ gap: 18, alignItems: "flex-end" }}>
                <div className="field">
                  {t("추론 강도", "Effort")}
                  <Seg
                    label={t("추론 강도", "Effort")}
                    value={a.effort ?? "medium"}
                    onChange={(v) => set("effort", v)}
                    options={EFFORTS()}
                  />
                </div>
                <div style={{ flex: "1 1 180px" }}>
                  <Labelled label={t("모델 연결", "Model connection")}>
                    <select value={a.connection ?? ""} onChange={(e) => set("connection", e.target.value)}>
                      <option value="">
                        {t("설정대로", "As in the settings")} ({keys.find((c) => c.used)?.connection.name ?? login})
                      </option>
                      <option value={LOGIN}>{login}</option>
                      {keys.map((c) => (
                        <option key={c.connection.id} value={c.connection.id}>
                          {t(`API 키: ${c.connection.name}`, `API key: ${c.connection.name}`)}
                        </option>
                      ))}
                    </select>
                  </Labelled>
                </div>
              </div>
            </section>
          )}
          <section className="sect">
            <h3>{t("하네스 더 조이기", "A tighter harness")}</h3>
            <div className="row wrap" style={{ gap: 14, alignItems: "flex-end" }}>
              {(
                [
                  ["max_rounds", t("스스로 고칠 횟수", "Times it may fix itself"), "2"],
                  ["max_files", t("바꿀 수 있는 파일 수", "Files it may change"), t("제한 없음", "no limit")],
                  ["max_lines", t("바꿀 수 있는 줄 수", "Lines it may change"), t("제한 없음", "no limit")],
                ] as const
              ).map(([k, n, ph]) => (
                <div key={k} style={{ flex: "1 1 130px" }}>
                  <Labelled label={n}>
                    <Text
                      type="number"
                      value={String(h[k] ?? "")}
                      placeholder={ph}
                      onSave={(v) => set(["harness", k], v === "" ? null : Number(v))}
                    />
                  </Labelled>
                </div>
              ))}
            </div>
            <div className="field">
              {t("결과에 꼭 들어가야 할 것", "What its result has to contain")}
              <div className="row wrap" style={{ gap: 6 }}>
                {PARTS().map(([k, n]) => {
                  const on = !!h.require?.includes(k);
                  return (
                    <button
                      type="button"
                      key={k}
                      className={`chip pressable ${on ? "run" : ""}`}
                      aria-pressed={on}
                      onClick={() =>
                        set(["harness", "require"], on ? h.require!.filter((x) => x !== k) : [...(h.require ?? []), k])
                      }
                    >
                      {on && <Icon name="check" size={13} width={2.5} />}
                      {n}
                    </button>
                  );
                })}
              </div>
            </div>
            <Labelled
              label={t("시작하기 전에 돌릴 명령", "Commands to run first")}
              help={t("결과를 에이전트에게 줍니다", "The agent gets their output")}
            >
              <Lines mono value={h.before ?? []} placeholder="npm ci" onSave={(v) => set(["harness", "before"], v)} />
            </Labelled>
          </section>
          <section className="sect">
            <h3>{t("도구", "Tools")}</h3>
            <Mcp list={a.mcp ?? {}} secrets={secrets ?? []} onChange={(v) => set("mcp", v)} />
            {a.runner === "claude-code" && (
              <Labelled
                label={t("더 쓸 수 있는 도구", "Extra tools")}
                help={t("한 줄에 하나씩, Claude Code의 도구 이름", "Claude Code tools, one on each line")}
              >
                <Lines
                  mono
                  value={a.tools ?? []}
                  placeholder={"WebSearch\nBash(git log *)"}
                  onSave={(v) => set("tools", v)}
                />
              </Labelled>
            )}
            <label className="check">
              <Switch
                label={t("셸의 인터넷", "Internet for its shell")}
                on={h.network === true}
                onChange={(v) => set(["harness", "network"], v ? true : null)}
              />
              {t("에이전트가 부른 명령이 인터넷을 써도 됨", "Commands it runs may use the internet")}
            </label>
          </section>
          <section className="sect">
            <h3>{t("한도", "Limits")}</h3>
            <div className="row wrap" style={{ gap: 14, alignItems: "flex-start" }}>
              <div style={{ flex: "1 1 110px" }}>
                <Labelled label={t("시간 한도 (분)", "Time limit (min)")}>
                  <Text
                    type="number"
                    value={String(a.limits?.minutes ?? "")}
                    placeholder={t("기본 60", "60 as it comes")}
                    onSave={(v) => set(["limits", "minutes"], v ? Number(v) : null)}
                  />
                </Labelled>
              </div>
              {a.runner === "claude-code" && (
                <div style={{ flex: "1 1 110px" }}>
                  <Labelled label={t("비용 한도 (USD)", "Cost limit (USD)")}>
                    <Text
                      type="number"
                      value={String(a.limits?.cost_usd ?? "")}
                      placeholder={t("제한 없음", "no limit")}
                      onSave={(v) => set(["limits", "cost_usd"], v ? Number(v) : null)}
                    />
                  </Labelled>
                </div>
              )}
            </div>
          </section>
        </div>
      )}
    </details>
  );
}

function Mcp({
  list,
  secrets,
  onChange,
}: {
  list: Record<string, Json>;
  secrets: string[];
  onChange: (v: Json) => void;
}) {
  const [name, setName] = useState(""),
    [what, setWhat] = useState(""),
    [open, setOpen] = useState(false);
  const add = () => {
    const url = /^https?:/.test(what.trim()),
      [command, ...args] = what.trim().split(/\s+/);
    onChange({ ...list, [name]: url ? { url: what.trim() } : { command, args } });
    setName("");
    setWhat("");
    setOpen(false);
  };
  return (
    <div className="col" style={{ gap: 10 }}>
      <div className="row">
        <span className="field grow">{t("MCP 서버", "MCP servers")}</span>
        {!open && (
          <Button small icon="plus" onClick={() => setOpen(true)}>
            {t("연결", "Connect")}
          </Button>
        )}
      </div>
      {Object.entries(list).map(([k, m]) => (
        <div key={k} className="card col" style={{ padding: 14 }}>
          <div className="row">
            <span className="tile" style={{ width: 28, height: 28, borderRadius: 8, background: "#107569" }}>
              <Icon name="link" size={14} width={2} />
            </span>
            <span className="grow">
              <b style={{ fontWeight: 600 }}>{k}</b>
              <span className="sub mono cut" style={{ display: "block" }}>
                {m.url ?? [m.command, ...(m.args ?? [])].join(" ")}
              </span>
            </span>
            <Button
              small
              kind="ghost"
              icon="x"
              name={t("빼기", "Remove")}
              onClick={() => {
                const n = { ...list };
                delete n[k];
                onChange(n);
              }}
            />
          </div>
          <div className="row wrap" style={{ gap: 12, alignItems: "flex-start" }}>
            <div style={{ flex: "1 1 190px" }}>
              <Labelled
                label={t("쓸 수 있는 도구", "Tools it may use")}
                help={t(
                  "비우면 모두. 읽기 도구만 적기를 권합니다",
                  "All of them when empty. Naming only reading tools is safer",
                )}
              >
                <Lines
                  mono
                  value={m.allow ?? []}
                  placeholder="get_issue"
                  onSave={(v) => onChange({ ...list, [k]: { ...m, allow: v } })}
                />
              </Labelled>
            </div>
            <div style={{ flex: "1 1 190px" }}>
              <Labelled
                label={
                  m.url
                    ? t("헤더에 넣을 비밀값", "Secrets for headers")
                    : t("환경 변수에 넣을 비밀값", "Secrets for variables")
                }
                help={
                  secrets.length
                    ? t(
                        `이름=비밀값 이름. 저장된 것: ${secrets.join(", ")}`,
                        `NAME=name of the secret. Saved: ${secrets.join(", ")}`,
                      )
                    : t("설정에서 먼저 저장하세요", "Save them in Settings first")
                }
              >
                <Lines
                  mono
                  value={Object.entries(m.secrets ?? {}).map(([a, b]) => `${a}=${b}`)}
                  onSave={(v) =>
                    onChange({
                      ...list,
                      [k]: {
                        ...m,
                        secrets: Object.fromEntries(
                          v.map((x) => [x.split("=")[0].trim(), x.split("=").slice(1).join("=").trim()]),
                        ),
                      },
                    })
                  }
                />
              </Labelled>
            </div>
          </div>
        </div>
      ))}
      {open && (
        <div className="card col" style={{ padding: 14 }}>
          <div className="row wrap" style={{ gap: 12 }}>
            <div style={{ width: 150 }}>
              <Labelled label={t("이름", "Name")}>
                <input
                  type="text"
                  className="mono"
                  value={name}
                  placeholder="jira"
                  onChange={(e) => setName(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, "-"))}
                />
              </Labelled>
            </div>
            <div className="grow">
              <Labelled label={t("명령이나 주소", "Command or address")}>
                <input
                  type="text"
                  className="mono"
                  value={what}
                  placeholder="npx -y my-jira-mcp"
                  onChange={(e) => setWhat(e.target.value)}
                />
              </Labelled>
            </div>
          </div>
          <div className="row">
            <Button small kind="pri" disabled={!name || !what.trim()} onClick={add}>
              {t("연결", "Connect")}
            </Button>
            <Button small kind="ghost" onClick={() => setOpen(false)}>
              {t("그만두기", "Cancel")}
            </Button>
          </div>
        </div>
      )}
      {!open && !Object.keys(list).length && (
        <p className="sub">
          {t(
            "이 에이전트만 쓰는 MCP 서버를 연결합니다. 컴퓨터에 등록된 다른 MCP는 쓰지 않습니다.",
            "Servers for this agent alone. Others set up on this computer are not used.",
          )}
        </p>
      )}
    </div>
  );
}

function Beside({ text, info }: { text: string; info: AgentInfo }) {
  const [open, setOpen] = useState(false);
  return (
    <aside className="scroll beside">
      {info.used.length > 0 && (
        <section className="sect">
          <h3>{t("쓰는 곳", "Used in")}</h3>
          {info.used.map((u, i) => (
            <button
              type="button"
              key={i}
              className="row"
              style={{ fontSize: 13 }}
              onClick={() => go("pipelines", u.pipeline)}
            >
              <span className="grow">
                <span className="cut" style={{ display: "block" }}>
                  {u.step}
                </span>
                <span className="sub">{u.name}</span>
              </span>
              <span className={`chip ${u.version < info.version ? "wait" : ""}`}>v{u.version}</span>
            </button>
          ))}
        </section>
      )}
      <details className="more" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
        <summary>
          <b>{t("실제로 전달될 내용", "What it will be told")}</b>
        </summary>
        {open && <Told text={text} info={info} />}
      </details>
    </aside>
  );
}

/** Every word the agent gets, layer by layer. */
function Told({ text, info }: { text: string; info: AgentInfo }) {
  const { data: repos } = useCore<Json[]>("repositories.list"),
    [repo, setRepo] = useState(""),
    [write, setWrite] = useState(info.id.includes("develop")),
    [parts, setParts] = useState<Json[] | null>(null),
    [error, setError] = useState(""),
    [open, setOpen] = useState(-1);
  const where = repo || repos?.[0]?.id || "";
  useEffect(() => {
    let old = false;
    const timer = setTimeout(
      () =>
        call("agents.preview", { text, repository: where, write }).then(
          (p) => {
            if (old) return;
            setParts(p);
            setError("");
          },
          (e) => old || setError(e.message),
        ),
      350,
    );
    return () => {
      old = true;
      clearTimeout(timer);
    };
  }, [text, where, write]);
  const total = useMemo(() => parts?.reduce((n, p) => n + p.tokens, 0) ?? 0, [parts]);
  const layer: Record<string, [string, string]> = {
    rules: [t("Weir의 기본 규칙", "Weir's own rules"), "#5b6474"],
    team: [t("팀", "Team"), "#2e69f5"],
    repository: [t("레포지토리", "Repository"), "#17b26a"],
    pipeline: [t("파이프라인", "Pipeline"), "#0ba5ec"],
    agent: [t("에이전트", "Agent"), "#8b7cff"],
    step: [t("스텝", "Step"), "#e5a435"],
  };
  return (
    <div className="col" style={{ gap: 14, paddingTop: 12 }}>
      <span className="sub">{t(`모두 약 ${count(total)} 토큰`, `About ${count(total)} tokens in all`)}</span>
      <Labelled label={t("어느 레포지토리에서", "In which repository")}>
        <select value={where} onChange={(e) => setRepo(e.target.value)}>
          {!repos?.length && <option value="">{t("등록된 것이 없음", "None added")}</option>}
          {repos?.map((r) => (
            <option key={r.id} value={r.id}>
              {r.repository?.name ?? r.id}
            </option>
          ))}
        </select>
      </Labelled>
      <label className="check" style={{ fontSize: 13 }}>
        <input type="checkbox" checked={write} onChange={(e) => setWrite(e.target.checked)} />
        {t("코드를 바꾸는 스텝일 때", "In a step that changes code")}
      </label>
      {error && <div className="note bad">{said(error)}</div>}
      {total > 0 && (
        <div style={{ display: "flex", height: 8, borderRadius: 4, overflow: "hidden", gap: 2 }}>
          {parts!.map((p, i) => (
            <i key={i} style={{ width: `${(p.tokens / total) * 100}%`, background: layer[p.layer]?.[1] }} />
          ))}
        </div>
      )}
      <div className="col" style={{ gap: 2 }}>
        {parts?.map((p, i) => (
          <div key={i}>
            <button
              type="button"
              className="row"
              aria-expanded={open === i}
              style={{ width: "100%", padding: "6px 0", fontSize: 13 }}
              onClick={() => setOpen(open === i ? -1 : i)}
            >
              <i className="dot" style={{ background: layer[p.layer]?.[1] }} />
              <span className="grow cut">{p.layer === "rules" ? layer.rules[0] : p.name}</span>
              <span className="sub">{count(p.tokens)}</span>
            </button>
            {open === i && (
              <pre
                className="mono"
                style={{
                  margin: "2px 0 8px",
                  whiteSpace: "pre-wrap",
                  overflowWrap: "anywhere",
                  fontSize: 11.5,
                  color: "var(--ink2)",
                  background: "var(--ground)",
                  borderRadius: 8,
                  padding: 10,
                }}
              >
                {p.text}
              </pre>
            )}
          </div>
        ))}
      </div>
      <p className="sub">
        {t(
          "여기에 업무 내용과 앞 스텝의 결과가 더해집니다. 검토하는 에이전트에게 만든 에이전트의 대화는 주지 않습니다.",
          "The task and earlier results are added to this. A reviewer never sees the conversation of the agent it reviews.",
        )}
      </p>
    </div>
  );
}

const RawYaml = ({
  text,
  onChange,
  issues,
  name,
}: {
  text: string;
  onChange: (t: string) => void;
  issues: Issue[];
  name?: string;
}) => (
  <div className="grow" style={{ display: "flex", flexDirection: "column", padding: "0 22px 18px", gap: 10 }}>
    {name && (
      <div className="row">
        <span className="mono sub grow">{name}</span>
        <Button small icon="up" onClick={() => saveText(name, text, "text/yaml")}>
          {t("파일로 저장", "Save as a file")}
        </Button>
      </div>
    )}
    <textarea
      aria-label="YAML"
      className="mono grow"
      spellCheck={false}
      style={{ resize: "none" }}
      value={text}
      onChange={(e) => onChange(e.target.value)}
    />
    {issues.map((i, k) => (
      <div key={k} className={`note ${i.error ? "bad" : "wait"}`}>
        {i.line ? t(`${i.line}번째 줄: `, `Line ${i.line}: `) : ""}
        {said(i.message)}
      </div>
    ))}
  </div>
);
