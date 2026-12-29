import { useEffect, useRef, useState } from "react";
import { call, forget, go, keep, pickFolder, recall, refresh, toast, useAction, useCore, useKept } from "../lib/core";
import type { Json } from "../lib/types";
import { ago, t } from "../lib/words";
import { Button, Dialog, Labelled, Lines, Loading, Seg, Tabs } from "../ui/parts";
import { Connections } from "./Connections";
import { recordWord } from "./RunPane";

type Tab = "models" | "rules" | "secrets" | "general" | "record";
export function SettingsPage({ tab }: { tab?: string }) {
  const now = (["models", "rules", "secrets", "general", "record"].includes(tab ?? "") ? tab : "models") as Tab;
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1>{t("설정", "Settings")}</h1>
        <Tabs
          value={now}
          onChange={(v) => go("settings", v)}
          options={[
            ["models", t("모델 연결", "Model connections")],
            ["rules", t("팀 규칙", "Team rules")],
            ["secrets", t("비밀값", "Secrets")],
            ["general", t("일반", "General")],
            ["record", t("기록", "Record")],
          ]}
        />
      </div>
      <div className="body scroll">
        <div style={{ maxWidth: 760, margin: "0 auto", display: "flex", flexDirection: "column", gap: 28 }}>
          {
            {
              models: <Connections />,
              rules: <Rules />,
              secrets: <SecretList />,
              general: <General />,
              record: <Records />,
            }[now]
          }
        </div>
      </div>
    </div>
  );
}

function Rules() {
  const { data } = useCore<Json>("settings.get"),
    { data: docs } = useCore<Json[]>("rules.list"),
    // Only what was changed here, so that nothing saved elsewhere in the meantime is undone.
    [edits, setEdits] = useKept<Json>("team rules", {}),
    [open, setOpen] = useState<Json>(null),
    [busy, run] = useAction();
  if (!data) return <Loading />;
  const s = { ...data.settings, ...edits },
    set = (k: string, v: Json) => setEdits({ ...edits, [k]: v }),
    changed = Object.keys(edits).some((k) => JSON.stringify(edits[k]) !== JSON.stringify(data.settings[k])),
    uses = (f: string) => (s.context ?? []).some((c: Json) => c.file === f);
  return (
    <>
      <section className="sect">
        <h3>{t("모든 에이전트가 따르는 지침", "What every agent follows")}</h3>
        <textarea
          rows={7}
          aria-label={t("지침", "Instructions")}
          value={s.instructions ?? ""}
          placeholder={t("예: 고객 정보를 로그에 남기지 않습니다", "For example: never log customer data")}
          onChange={(e) => set("instructions", e.target.value)}
        />
      </section>
      <section className="sect">
        <div className="row">
          <h3 className="h3 grow">{t("규칙 문서", "Rule documents")}</h3>
          <Button small icon="plus" onClick={() => setOpen({ file: "", text: "" })}>
            {t("새 문서", "New document")}
          </Button>
        </div>
        <div className="card">
          {docs?.map((d, i) => (
            <div
              key={d.file}
              className="row"
              style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}
            >
              <button type="button" className="link mono grow cut" onClick={() => setOpen(d)}>
                {d.file}
              </button>
              <label className="check" style={{ fontSize: 13 }}>
                <input
                  type="checkbox"
                  checked={uses(d.file)}
                  onChange={(e) =>
                    set(
                      "context",
                      e.target.checked
                        ? [...(s.context ?? []), { file: d.file }]
                        : s.context.filter((c: Json) => c.file !== d.file),
                    )
                  }
                />
                {t("모두에게", "For everyone")}
              </label>
            </div>
          ))}
          {!docs?.length && (
            <p className="sub" style={{ padding: 13 }}>
              {t(
                "긴 규칙은 문서로 두고, 필요한 에이전트나 스텝에만 붙일 수 있습니다.",
                "Keep long rules as documents, and attach them only where they are needed.",
              )}
            </p>
          )}
        </div>
      </section>
      <section className="sect">
        <h3>{t("모든 레포지토리에서 보호할 경로", "Protected in every repository")}</h3>
        <Lines
          mono
          rows={3}
          value={s.protected ?? []}
          placeholder="**/secrets/**"
          aria-label={t("경로", "Paths")}
          onSave={(v) => set("protected", v)}
        />
      </section>
      <section className="sect">
        <h3>{t("작은 변경", "Small changes")}</h3>
        <div style={{ width: 320 }}>
          <Labelled
            label={t("파일 몇 개까지", "Up to how many files")}
            help={t("보호 경로가 있으면 하나라도 작은 변경이 아닙니다", "Never when a protected path is touched")}
          >
            <input
              type="number"
              min={0}
              value={s.small_files ?? 3}
              onChange={(e) => set("small_files", Number(e.target.value))}
            />
          </Labelled>
        </div>
      </section>
      <div className="row">
        <Button
          kind="pri"
          busy={busy}
          disabled={!changed}
          onClick={() =>
            run(async () => {
              await call("settings.save", { settings: s });
              setEdits({});
              refresh();
              toast(
                t(
                  "저장했습니다. 파이프라인을 다시 배포하면 적용됩니다.",
                  "Saved. Deploy the pipelines again to use this.",
                ),
              );
            })
          }
        >
          {changed ? t("저장", "Save") : t("저장됨", "Saved")}
        </Button>
      </div>
      {open && <Doc start={open} onClose={() => setOpen(null)} />}
    </>
  );
}
function Doc({ start, onClose }: { start: Json; onClose: () => void }) {
  const [file, setFile] = useState(start.file.replace(/^rules\/|\.md$/g, "")),
    [text, setText] = useState(start.text),
    [busy, run] = useAction();
  return (
    <Dialog wide title={start.file || t("새 규칙 문서", "New rule document")} onClose={onClose}>
      {!start.file && (
        <Labelled label={t("파일 이름", "File name")}>
          <input
            type="text"
            className="mono"
            value={file}
            placeholder="code-style"
            onChange={(e) => setFile(e.target.value.replace(/[^\w가-힣-]/g, "-"))}
          />
        </Labelled>
      )}
      <textarea
        className="mono"
        rows={18}
        aria-label={t("내용", "Text")}
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div>
        <Button
          kind="pri"
          busy={busy}
          disabled={!file}
          onClick={() =>
            run(async () => {
              await call("rules.save", { file: `rules/${file}.md`, text });
              refresh("rules.");
              onClose();
            })
          }
        >
          {t("저장", "Save")}
        </Button>
      </div>
    </Dialog>
  );
}

const WANTED = "wanted secrets";
/** To where these can be saved. Those of an extension have a page of their own. */
export function saveSecrets(names: string[]) {
  const own = names.filter((n) => !n.includes("/"));
  if (!own.length) return go("extensions", names[0].split("/")[0]);
  keep(WANTED, own);
  go("settings", "secrets");
}

function SecretList() {
  // Somebody who comes here for some of them does not have to remember what they are called.
  const [wanted] = useState<string[]>(() => recall(WANTED) ?? []);
  useEffect(() => forget(WANTED), []);
  const { data } = useCore<string[]>("secrets.list"),
    [name, setName] = useState(wanted[0] ?? ""),
    [value, setValue] = useState(""),
    [busy, run] = useAction(),
    box = useRef<HTMLInputElement>(null),
    left = wanted.filter((n) => !data?.includes(n) && n !== name);
  return (
    <section className="sect">
      <h3>{t("저장한 비밀값", "Saved secrets")}</h3>
      <p className="sub" style={{ marginTop: -6 }}>
        {t(
          "값은 키체인에만 있고 다시 볼 수 없습니다. 파이프라인과 확장에는 이름만 적습니다.",
          "Values stay in the keychain and cannot be shown again. Pipelines and extensions only name them.",
        )}
      </p>
      <div className="card">
        {data?.map((n, i) => (
          <div key={n} className="row" style={{ padding: "8px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
            <span className="mono grow">{n}</span>
            <Button
              small
              kind="ghost"
              className="bad"
              onClick={() =>
                run(async () => {
                  await call("secrets.delete", { name: n });
                  refresh("secrets.", "extensions.");
                })
              }
            >
              {t("지우기", "Delete")}
            </Button>
          </div>
        ))}
        {!data?.length && (
          <p className="sub" style={{ padding: 13 }}>
            {t("아직 없습니다.", "None yet.")}
          </p>
        )}
      </div>
      <div className="row wrap" style={{ alignItems: "flex-end" }}>
        <div style={{ flex: "1 1 180px" }}>
          <Labelled label={t("이름", "Name")}>
            <input
              type="text"
              className="mono"
              value={name}
              placeholder="SLACK_WEBHOOK"
              onChange={(e) => setName(e.target.value.trim())}
            />
          </Labelled>
        </div>
        <div style={{ flex: "2 1 240px" }}>
          <Labelled label={t("값", "Value")}>
            <input
              ref={box}
              type="password"
              autoComplete="off"
              autoFocus={wanted.length > 0}
              value={value}
              onChange={(e) => setValue(e.target.value)}
            />
          </Labelled>
        </div>
        <Button
          kind="pri"
          busy={busy}
          disabled={!name || !value}
          onClick={() =>
            run(async () => {
              await call("secrets.set", { name, value });
              setName(left[0] ?? "");
              setValue("");
              if (left.length) box.current?.focus();
              refresh("secrets.");
              toast(t("저장했습니다", "Saved"));
            })
          }
        >
          {t("저장", "Save")}
        </Button>
      </div>
      {left.length > 0 && (
        <p className="row wrap sub" style={{ gap: 6 }}>
          {t("아직 없는 것:", "Not there yet:")}
          {left.map((n) => (
            <button
              type="button"
              key={n}
              className="link mono"
              onClick={() => {
                setName(n);
                box.current?.focus();
              }}
            >
              {n}
            </button>
          ))}
        </p>
      )}
    </section>
  );
}

/** Where the checkouts of runs are. The core says why a folder cannot be used. */
function Trees({ value, own, onSave }: { value: string; own: string; onSave: (v: string) => void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const settle = (v: string) => {
    setText(v.trim());
    if (v.trim() !== value) onSave(v.trim());
  };
  return (
    <Labelled
      label={t("작업 폴더", "Checkouts")}
      help={t(
        "실행마다 이 안에 번호 폴더가 생깁니다. 비워 두면 칸에 흐리게 보이는 폴더를 씁니다. 공백 없는 경로를 쓰세요.",
        "Every run gets a numbered folder in here. Left empty, the one shown in grey is used. Use a path without spaces.",
      )}
    >
      <div className="row">
        <input
          type="text"
          className="mono"
          value={text}
          placeholder={own}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => settle(text)}
          onKeyDown={(e) => e.key === "Enter" && settle(text)}
        />
        <Button
          icon="folder"
          name={t("찾기", "Browse")}
          onClick={async () => {
            const d = await pickFolder();
            if (d) settle(d);
          }}
        />
      </div>
    </Labelled>
  );
}

/** A number from 1 to 32. What stands in the box is what holds. */
function HowMany({ label, value, onSave }: { label: string; value: number; onSave: (n: number) => void }) {
  const [text, setText] = useState(String(value)),
    [saved, setSaved] = useState(false);
  useEffect(() => setText(String(value)), [value]);
  useEffect(() => {
    const timer = saved && setTimeout(() => setSaved(false), 1500);
    return () => void (timer && clearTimeout(timer));
  }, [saved]);
  const settle = () => {
    const n = Math.min(32, Math.max(1, Math.round(Number(text)) || value));
    setText(String(n));
    if (n === value) return;
    onSave(n);
    setSaved(true);
  };
  return (
    <Labelled label={label} help={saved ? t("적용됨", "In use now") : undefined}>
      <input
        type="number"
        min={1}
        max={32}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={settle}
        onKeyDown={(e) => e.key === "Enter" && settle()}
      />
    </Labelled>
  );
}

function General() {
  const { data } = useCore<Json>("settings.get"),
    [busy, run] = useAction(),
    [theme, setTheme] = useState(document.documentElement.dataset.theme === "light" ? "light" : "dark"),
    [now, setNow] = useState<Json>(null);
  useEffect(() => setNow(null), [data]);
  if (!data) return <Loading />;
  const s = now ?? data.settings;
  const save = (next: Json, done?: string) => {
    setNow(next);
    void run(async () => {
      await call("settings.save", { settings: next }).catch((e) => {
        // Not saved, so do not show it as if it were.
        setNow(null);
        throw e;
      });
      refresh("settings.", "overview");
      if (done) toast(done);
    });
  };
  return (
    <>
      <section className="sect">
        <h3>{t("화면", "Display")}</h3>
        <div className="row wrap" style={{ gap: 20 }}>
          <div className="field">
            {t("테마", "Theme")}
            <Seg
              label={t("테마", "Theme")}
              value={theme}
              options={[
                ["dark", t("어둡게", "Dark")],
                ["light", t("밝게", "Light")],
              ]}
              onChange={(v) => {
                setTheme(v);
                localStorage.setItem("weir-theme", v);
                if (v === "light") document.documentElement.dataset.theme = "light";
                else delete document.documentElement.dataset.theme;
              }}
            />
          </div>
          <div className="field">
            {t("언어", "Language")}
            <Seg
              label={t("언어", "Language")}
              value={s.language || "ko"}
              options={[
                ["ko", "한국어"],
                ["en", "English"],
              ]}
              onChange={(v) => save({ ...s, language: v })}
            />
          </div>
        </div>
        <p className="sub">
          {t(
            "언어는 화면과 에이전트가 쓰는 글에 모두 적용됩니다.",
            "The language applies to this window and to what agents write.",
          )}
        </p>
      </section>
      <section className="sect">
        <h3>{t("동시 실행", "At once")}</h3>
        <div className="row" style={{ gap: 16 }}>
          <div style={{ width: 150 }}>
            <HowMany
              label={t("동시에 도는 실행", "Runs at once")}
              value={s.max_runs ?? 4}
              onSave={(n) => save({ ...s, max_runs: n })}
            />
          </div>
          <div style={{ width: 150 }}>
            <HowMany
              label={t("동시에 일하는 에이전트", "Agents at once")}
              value={s.max_agents ?? 4}
              onSave={(n) => save({ ...s, max_agents: n })}
            />
          </div>
        </div>
        <p className="sub">
          {t(
            "1에서 32까지. 넘치는 일은 기다렸다가 시작합니다. 컴퓨터가 느려지면 줄이세요.",
            "1 to 32. What is more waits its turn. Lower it when the computer gets slow.",
          )}
        </p>
      </section>
      <section className="sect">
        <h3>{t("폴더", "Folders")}</h3>
        <div className="card">
          {[
            [
              t("설정", "Settings"),
              data!.home,
              t(
                "파이프라인, 에이전트, 규칙. Git에 올려 팀과 나눌 수 있습니다",
                "Pipelines, agents and rules. Put it in Git to share with your team",
              ),
            ],
            [t("기록", "Records"), data!.data, t("실행과 승인 기록", "Runs and approvals")],
          ].map(([k, v, w], i) => (
            <div key={k} style={{ padding: "10px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
              <b style={{ fontWeight: 600 }}>{k}</b> <span className="sub">{w}</span>
              <div className="mono sub">{v}</div>
            </div>
          ))}
        </div>
        <Trees
          value={s.trees ?? ""}
          own={data!.trees}
          onSave={(v) => save({ ...s, trees: v }, t("다음 실행부터 여기에서 일합니다", "The next run works in there"))}
        />
      </section>
      <section className="sect">
        <h3>{t("승인이 막을 수 있는 것", "What approvals can and cannot stop")}</h3>
        <p style={{ color: "var(--ink2)" }}>
          {t(
            "Weir의 승인은 에이전트와 파이프라인을 멈춥니다. 이 컴퓨터에서 도는 다른 프로그램까지 막지는 못합니다. 병합을 확실히 지키려면 GitHub나 GitLab에서 기준 브랜치를 보호하고 리뷰를 필수로 하세요.",
            "Weir's approvals hold back agents and pipelines. They cannot hold back other programs on this computer. To be sure about merges, protect the base branch on GitHub or GitLab and require a review.",
          )}
        </p>
      </section>
      <div>
        <Button busy={busy} onClick={() => go("setup")}>
          {t("처음 설정 다시 보기", "Open the first-time setup")}
        </Button>
      </div>
    </>
  );
}

function Records() {
  const { data } = useCore<Json[]>("record");
  if (!data) return <Loading />;
  return (
    <section className="sect">
      <h3>{t("누가 무엇을 결정했나", "Who decided what")}</h3>
      <p className="sub" style={{ marginTop: -6 }}>
        {t("고치거나 지울 수 없습니다.", "This cannot be changed or deleted.")}
      </p>
      <div className="card">
        {data.map((r, i) => (
          <div
            key={r.id}
            className="row"
            style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0, alignItems: "flex-start" }}
          >
            <span className="sub" style={{ width: 82 }}>
              {ago(r.at)}
            </span>
            <span className="grow">
              <b style={{ fontWeight: 600 }}>{r.who === "weir" ? "Weir" : r.who}</b> {recordWord(r.what)}
              {r.title && (
                <>
                  {" "}
                  <button type="button" className="link" onClick={() => go("runs", r.run_id)}>
                    {r.title}
                  </button>
                </>
              )}
              {r.detail?.pipeline && !r.title && (
                <span className="mono">
                  {" "}
                  {r.detail.pipeline} v{r.detail.number}
                </span>
              )}
              {r.detail?.reason && (
                <span className="sub" style={{ display: "block" }}>
                  {r.detail.reason}
                </span>
              )}
              {r.detail?.choices?.map((c: Json, k: number) => (
                <span key={k} className="sub" style={{ display: "block" }}>
                  {c.question} {c.label}
                </span>
              ))}
            </span>
          </div>
        ))}
        {!data.length && (
          <p className="sub" style={{ padding: 13 }}>
            {t("아직 없습니다.", "None yet.")}
          </p>
        )}
      </div>
    </section>
  );
}
