import { useEffect, useState } from "react";
import { call, go, pickFolder, refresh, toast, useAction, useCore } from "../lib/core";
import type { Entry, Extension, ExtensionList, Json } from "../lib/types";
import { said } from "../lib/said";
import { t, with_ } from "../lib/words";
import { Fill } from "../ui/Fill";
import { Icon, type IconName } from "../ui/icons";
import { Button, Dialog, Form, Labelled, Loading, Seg } from "../ui/parts";

/** What an extension can be. A host is several steps together that belong to one interface. */
type Kind = Entry["kind"] | "host";
const KINDS: Kind[] = ["trigger", "step", "host", "notifier", "runner"];
const ICON: Record<Kind, IconName> = {
    trigger: "play",
    step: "code",
    host: "branch",
    runner: "bot",
    notifier: "bell",
  },
  COLOR: Record<Kind, string> = {
    trigger: "#155eef",
    step: "#107569",
    host: "#a15c07",
    runner: "#5b4be0",
    notifier: "#c4320a",
  };
const word = (k: Kind) =>
  ({
    trigger: t("트리거", "Trigger"),
    step: t("스텝", "Step"),
    host: t("코드 저장소", "Code host"),
    runner: t("실행기", "Runner"),
    notifier: t("알림", "Notifier"),
  })[k];
/** One thing on this page: an entry of an extension, or a whole one that is a host. */
type Card = Omit<Entry, "kind"> & { kind: Kind };
const isHost = (x: Extension) => x.provides.includes("host");
const cardsOf = ({ extensions, host }: ExtensionList): { e: Card; x: Extension | null }[] => {
  // The steps of a host are used through the interface, so they are listed once and not for every host.
  const shared = new Set(host.entries.map((e) => e.id));
  return [
    ...[...BUILT_IN(), ...host.entries].map((e) => ({ e, x: null })),
    ...extensions.flatMap((x) => x.entries.filter((e) => !isHost(x) || !shared.has(e.id)).map((e) => ({ e, x }))),
    ...extensions.filter(isHost).map((x) => {
      const { name, title, description } = x;
      return { e: { ...NOTHING, id: name, kind: "host" as Kind, use: name, title, description }, x };
    }),
  ];
};
const NOTHING = { config: {}, output: {}, changes_outside: false };
const BUILT_IN = (): (Card & { core: true })[] =>
  [
    [
      "trigger",
      "core/manual",
      t("직접 시작", "Started by hand"),
      t("사람이 요청을 적어 시작", "A person writes a request"),
    ],
    [
      "trigger",
      "core/schedule",
      t("예약", "Schedule"),
      t("정해진 시각마다. 놓친 것은 한 번만", "At set times. Missed ones run once"),
    ],
    [
      "step",
      "core/agent",
      t("에이전트", "Agents"),
      t("한 명이나 여러 명, 동시에나 차례로", "One or more, at once or in turn"),
    ],
    ["step", "core/approval", t("사람 승인", "Approval"), t("산출물을 보고 결정", "A person looks and decides")],
    [
      "step",
      "core/command",
      t("명령 실행", "Command"),
      t("샌드박스 안에서 명령을 돌림", "Runs a command in a sandbox"),
    ],
    ["step", "core/http", t("HTTP 호출", "HTTP call"), t("주소 하나로 다른 서비스를 부름", "Calls another service")],
    ["step", "core/ask", t("사람에게 묻기", "Question"), t("답을 받을 때까지 멈춤", "Stops until it is answered")],
    ["step", "core/wait", t("기다리기", "Wait"), t("정한 시간 뒤에 이어 감", "Goes on after some time")],
    [
      "notifier",
      "core/desktop",
      t("바탕화면 알림", "Desktop"),
      t("결정할 일이 생기면 알림", "When something waits for you"),
    ],
  ].map(([kind, use, title, description]) => ({
    id: use,
    kind: kind as Kind,
    use,
    title,
    description,
    config: {},
    output: {},
    changes_outside: false,
    core: true as const,
  }));

export function ExtensionsPage({ name }: { name?: string }) {
  const { data } = useCore<ExtensionList>("extensions.list"),
    [kind, setKind] = useState<Kind>("trigger"),
    [dialog, setDialog] = useState<"" | "new" | "install">(""),
    [pick, setPick] = useState("");
  const all = data ? cardsOf(data) : [],
    cards = all.filter((c) => c.e.kind === kind);
  useEffect(() => {
    const of = all.filter((c) => c.x?.name === name),
      first = of.find((c) => c.e.kind === "host") ?? of[0];
    if (first) {
      setKind(first.e.kind);
      setPick(first.e.use);
    }
    // It may have been made a moment ago, and not be in the list yet.
  }, [name, data?.extensions.some((x) => x.name === name)]);
  const cur = cards.find((c) => c.e.use === pick) ?? cards.find((c) => c.x) ?? cards[0];
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1>{t("확장", "Extensions")}</h1>
        <Seg
          label={t("종류", "Kind")}
          value={kind}
          onChange={(k) => {
            setKind(k);
            setPick("");
          }}
          options={KINDS.map((k) => [k, word(k)])}
        />
        <span className="grow" />
        <Button icon="folder" onClick={() => setDialog("install")}>
          {t("폴더에서 설치", "Install from a folder")}
        </Button>
        <Button kind="pri" icon="plus" onClick={() => setDialog("new")}>
          {t("직접 만들기", "Make your own")}
        </Button>
      </div>
      {!data ? (
        <Loading />
      ) : (
        <div className="split">
          <div className="grow scroll" style={{ padding: 20 }}>
            {data.broken.map((b) => (
              <div key={b.dir} className="note bad" style={{ marginBottom: 12 }}>
                <b className="mono">{b.dir}</b>
                <br />
                {said(b.error)}
              </div>
            ))}
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(218px, 1fr))", gap: 12 }}>
              {cards.map(({ e, x }) => (
                <button
                  type="button"
                  key={e.use}
                  className="card"
                  aria-pressed={cur?.e.use === e.use}
                  style={{
                    padding: 15,
                    display: "flex",
                    flexDirection: "column",
                    gap: 10,
                    boxShadow: cur?.e.use === e.use ? "0 0 0 2px var(--blue-line)" : undefined,
                  }}
                  onClick={() => setPick(e.use)}
                >
                  <span className="row" style={{ justifyContent: "space-between" }}>
                    <span className="tile" style={{ background: COLOR[e.kind] }}>
                      <Icon name={ICON[e.kind]} size={17} width={2} />
                    </span>
                    {x ? (
                      x.dev ? (
                        <span className="chip wait">{t("개발 중", "In development")}</span>
                      ) : (
                        <span className="sub">v{x.version}</span>
                      )
                    ) : (
                      <span className="sub">{t("기본", "Built in")}</span>
                    )}
                  </span>
                  <span>
                    <b style={{ display: "block", fontWeight: 600 }}>{e.title || e.id}</b>
                    <span className="sub">{e.description}</span>
                  </span>
                </button>
              ))}
            </div>
            {!cards.length && <p className="sub">{t("아직 없습니다.", "None yet.")}</p>}
          </div>
          {cur && <Detail key={cur.e.use + (cur.x?.dev ?? "")} e={cur.e} x={cur.x} />}
        </div>
      )}
      {dialog === "new" && <Make onClose={() => setDialog("")} start={kind} />}
      {dialog === "install" && <Install onClose={() => setDialog("")} />}
    </div>
  );
}

function Detail({ e, x }: { e: Card; x: Extension | null }) {
  const [value, setValue] = useState<Record<string, Json>>({}),
    [out, setOut] = useState<Json>(null),
    [busy, run] = useAction(),
    { data: secrets } = useCore<string[]>("secrets.list");
  const trying = () => run(async () => setOut(await call("extensions.try", { use: e.use, config: value })));
  return (
    <aside
      className="scroll"
      style={{
        width: 372,
        flex: "none",
        borderLeft: "1px solid var(--line)",
        padding: 20,
        display: "flex",
        flexDirection: "column",
        gap: 18,
      }}
    >
      <div>
        <h2 style={{ fontSize: 17, fontWeight: 650 }}>{e.title || e.id}</h2>
        <p className="sub">{e.description}</p>
      </div>
      <div className="row wrap" style={{ gap: 6 }}>
        <span className="chip mono">{e.use}</span>
        {e.changes_outside && <span className="chip wait">{t("밖을 바꿈", "Changes something outside")}</span>}
        {x && e.kind !== "host" && <span className="chip">{x.title}</span>}
      </div>
      {!x ? (
        <p>
          {e.use.startsWith("host/")
            ? t(
                "레포지토리가 있는 곳의 확장이 이 일을 합니다. GitHub든 GitLab이든 파이프라인은 그대로입니다.",
                "The extension for the host of the repository does this. A pipeline stays the same on GitHub and GitLab.",
              )
            : t(
                "Weir에 들어 있는 기능입니다. 파이프라인 편집기에서 설정합니다.",
                "Part of Weir. Set it up in the pipeline editor.",
              )}
        </p>
      ) : (
        <>
          {x.dev && <Checks x={x} />}
          <Fill key={JSON.stringify(x.values)} x={x} />
          {e.kind === "host" ? (
            <p className="sub">
              {t(
                "레포지토리의 원격 주소를 보고 고릅니다. 레포지토리 화면에서 직접 고를 수도 있습니다.",
                "Chosen by the remote address of a repository. You can also choose it on the page of the repository.",
              )}
            </p>
          ) : (
            <section className="sect">
              <h3>
                {e.kind === "trigger"
                  ? t("설정하고 지금 있는 것 보기", "Fill it in and see what is there")
                  : t("설정하고 시험하기", "Fill it in and try it")}
              </h3>
              <Form fields={e.config} value={value} onChange={setValue} secrets={secrets ?? []} />
              {e.kind !== "runner" && (
                <div className="row">
                  <Button icon="play" busy={busy} onClick={trying}>
                    {t("시험", "Try it")}
                  </Button>
                  <span className="sub">{t("아무것도 보내거나 시작하지 않습니다", "Nothing is sent or started")}</span>
                </div>
              )}
              {out &&
                (out.ok ? (
                  <div className="note ok col" style={{ gap: 6 }}>
                    <b>
                      {e.kind === "trigger"
                        ? t(`${out.count}건을 찾았습니다`, `Found ${out.count}`)
                        : t("잘 돌았습니다", "It worked")}
                    </b>
                    <pre
                      className="mono"
                      style={{
                        margin: 0,
                        whiteSpace: "pre-wrap",
                        overflowWrap: "anywhere",
                        fontSize: 12,
                        maxHeight: 220,
                        overflow: "auto",
                      }}
                    >
                      {JSON.stringify(
                        e.kind === "trigger" ? out.events.map((v: Json) => v.data) : (out.result.output ?? out.result),
                        null,
                        2,
                      )}
                    </pre>
                  </div>
                ) : (
                  <div className="note bad" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
                    {said(out.error)}
                  </div>
                ))}
            </section>
          )}
          {Object.keys(e.output).length > 0 && (
            <section className="sect">
              <h3>{t("내보내는 값", "What it gives")}</h3>
              <div className="card">
                {Object.entries(e.output).map(([k, f], i) => (
                  <div
                    key={k}
                    className="row"
                    style={{ padding: "8px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}
                  >
                    <span className="mono grow">{e.kind === "trigger" ? `event.${k}` : `output.${k}`}</span>
                    <span className="sub">{f.type}</span>
                  </div>
                ))}
              </div>
            </section>
          )}
          <Declared x={x} />
          {x.used.length > 0 && (
            <p className="sub">
              {t("쓰는 파이프라인: ", "Used in: ")}
              {x.used.map((u) => (
                <button
                  type="button"
                  key={u}
                  className="link"
                  style={{ marginRight: 8, fontSize: 12.5 }}
                  onClick={() => go("pipelines", u)}
                >
                  {u}
                </button>
              ))}
            </p>
          )}
        </>
      )}
    </aside>
  );
}
const Declared = ({ x }: { x: Extension }) => (
  <section className="sect">
    <h3>{t("확장이 밝힌 내용", "What the extension says it uses")}</h3>
    <div className="card">
      {[
        [t("시작하는 명령", "Started with"), [x.run ?? ""].flat().join(" ")],
        [t("인터넷", "Internet"), x.permissions.network.join(", ")],
        [t("비밀값", "Secrets"), x.permissions.secrets.join(", ")],
        [t("이 컴퓨터의 명령", "Commands here"), (x.permissions.commands ?? []).join(", ")],
        [
          t("밖을 바꾸는 기능", "Changes outside"),
          x.entries
            .filter((e) => e.changes_outside)
            .map((e) => e.title || e.id)
            .join(", "),
        ],
      ].map(([k, v], i) => (
        <div
          key={k}
          className="row"
          style={{ padding: "8px 13px", borderTop: i ? "1px solid var(--line)" : 0, alignItems: "flex-start" }}
        >
          <span className="sub" style={{ width: 112 }}>
            {k}
          </span>
          <span className="grow" style={{ overflowWrap: "anywhere" }}>
            {v || t("없음", "none")}
          </span>
        </div>
      ))}
    </div>
    <p className="sub">
      {t(
        "비밀값은 여기 적힌 것만 전달합니다. 인터넷과 명령은 알려 줄 뿐 막지는 못하니, 믿을 수 있는 확장만 설치하세요.",
        "Only the secrets listed here are handed over. Internet and commands are shown but not blocked, so install only what you trust.",
      )}
    </p>
  </section>
);

/** Runs the example inputs again after every save. */
function Checks({ x }: { x: Extension }) {
  const [list, setList] = useState<Json[] | null>(null),
    [busy, run] = useAction();
  useEffect(() => {
    let on = true,
      last = "";
    const go = async () => {
      try {
        const r = await call("extensions.check", { dir: x.dir });
        if (on && JSON.stringify(r) !== last) {
          last = JSON.stringify(r);
          setList(r);
        }
      } catch {
        /* shown as broken */
      }
    };
    void go();
    const timer = setInterval(go, 4000);
    return () => {
      on = false;
      clearInterval(timer);
    };
  }, [x.dir]);
  const ok = !!list?.every((c) => c.ok);
  return (
    <section className="sect">
      <div className="row">
        <h3 className="h3 grow">{t("저장할 때마다 점검", "Checked as you save")}</h3>
        {list && (
          <span className={`chip ${ok ? "ok" : "bad"}`}>
            {ok ? t("모두 통과", "All passed") : t("고칠 것 있음", "Needs work")}
          </span>
        )}
      </div>
      <div className="card">
        {list?.map((c, i) => (
          <div key={c.name} style={{ padding: "8px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
            <div className="row">
              <i className={`dot ${c.ok ? "ok" : "bad"}`} />
              <span className="grow mono cut">{c.name}</span>
            </div>
            {!c.ok && (
              <p className="sub" style={{ paddingLeft: 16, color: "var(--red-ink)", overflowWrap: "anywhere" }}>
                {c.detail}
              </p>
            )}
          </div>
        )) ?? <Loading />}
      </div>
      <p className="sub mono" style={{ overflowWrap: "anywhere" }}>
        {x.dir}
      </p>
      <div className="row">
        <Button
          kind="pri"
          busy={busy}
          disabled={!ok}
          onClick={() =>
            run(async () => {
              const r = await call("extensions.install", { dir: x.dir });
              refresh("extensions.", "pipelines.");
              toast(
                t(
                  `${r.title} ${with_(r.version, "을", "를")} 설치했습니다. 이제 배포한 파이프라인에서 쓸 수 있습니다.`,
                  `Installed ${r.title} ${r.version}. Deployed pipelines can use it now.`,
                ),
              );
            })
          }
        >
          {t(`v${x.version} 설치`, `Install v${x.version}`)}
        </Button>
        <Button
          kind="ghost"
          onClick={() =>
            run(async () => {
              await call("extensions.undevelop", { name: x.name });
              refresh("extensions.");
            })
          }
        >
          {t("연결 끊기", "Stop following")}
        </Button>
      </div>
      <p className="sub">
        {t(
          "개발 중인 확장은 시험 실행에서 쓸 수 있습니다. 배포하려면 설치하세요.",
          "While in development it works in test runs. Install it to deploy.",
        )}
      </p>
    </section>
  );
}

function Make({ onClose, start }: { onClose: () => void; start: Kind }) {
  const [kind, setKind] = useState<Kind>(start),
    [lang, setLang] = useState<"js" | "python" | "shell">("js"),
    [name, setName] = useState(""),
    [done, setDone] = useState(""),
    [busy, run] = useAction();
  const main = { js: "main.mjs", python: "main.py", shell: "main.sh" }[lang],
    what = {
      trigger: t("시작할 일을 찾아 이벤트로 보내는 코드", "Finds things to start on"),
      step: t("입력을 받아 결과를 돌려주는 코드", "Takes input and gives a result"),
      host: t("PR 만들기, 검사 기다리기, 병합 코드", "Opens, checks and merges pull requests"),
      notifier: t("소식을 받아 내보내는 코드", "Passes news on"),
      runner: t("에이전트를 돌리는 코드", "Runs an agent"),
    }[kind];
  if (done)
    return (
      <Dialog title={t("만들었습니다", "It is ready")} onClose={onClose}>
        <p>
          {t(
            "바로 돌아가는 예시가 들어 있습니다. 편집기로 폴더를 열어 고치면, 저장할 때마다 이 화면에서 다시 점검합니다.",
            "It already works as an example. Open the folder in your editor. Every time you save, it is checked again here.",
          )}
        </p>
        <pre className="card mono" style={{ margin: 0, padding: 13, whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
          {done}
        </pre>
        <div className="row">
          <Button
            kind="pri"
            onClick={() => {
              onClose();
              go("extensions", name);
            }}
          >
            {t("확장 보기", "Show it")}
          </Button>
          <Button
            onClick={() => {
              void navigator.clipboard.writeText(done);
              toast(t("경로를 복사했습니다", "Copied the path"));
            }}
          >
            {t("경로 복사", "Copy the path")}
          </Button>
        </div>
      </Dialog>
    );
  return (
    <Dialog title={t("확장 만들기", "Make an extension")} onClose={onClose}>
      <div className="row wrap" style={{ gap: 16 }}>
        <div className="field">
          {t("종류", "Kind")}
          <Seg
            label={t("종류", "Kind")}
            value={kind}
            onChange={(k) => {
              setKind(k);
              if (k === "host" && lang === "shell") setLang("js");
            }}
            options={KINDS.map((k) => [k, word(k)])}
          />
        </div>
        <div className="field">
          {t("언어", "Language")}
          <Seg
            label={t("언어", "Language")}
            value={lang}
            onChange={setLang}
            options={[
              ["js", "JavaScript"],
              ["python", "Python"],
              ...(kind === "host" ? [] : [["shell", t("다른 언어", "Other")] as ["shell", string]]),
            ]}
          />
        </div>
      </div>
      <Labelled label={t("이름", "Name")} help={t("영어 소문자, 숫자, - 만", "Lower case letters, digits and -")}>
        <input
          type="text"
          className="mono"
          value={name}
          placeholder={{ host: "bitbucket", notifier: "teams" }[kind as string] ?? "deploy-event"}
          onChange={(e) => setName(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, "-"))}
        />
      </Labelled>
      <div className="card" style={{ padding: "10px 14px" }}>
        {[
          ["extension.yml", t("이름, 버전, 설정 항목, 필요한 권한", "Name, version, settings, permissions")],
          [main, what],
          ["fixtures/", t("시험에 쓸 예시 입력과 기대 결과", "Example input and what should come out")],
        ].map(([f, w]) => (
          <div key={f} className="row" style={{ padding: "4px 0" }}>
            <span className="mono" style={{ width: 150 }}>
              {f}
            </span>
            <span className="sub">{w}</span>
          </div>
        ))}
      </div>
      {kind === "runner" && (
        <div className="note wait">
          {t(
            "실행기는 시험 단계입니다. 규격이 바뀔 수 있습니다.",
            "Runners are experimental. Their contract may still change.",
          )}
        </div>
      )}
      <div className="row">
        <Button
          kind="pri"
          busy={busy}
          disabled={!name}
          onClick={() =>
            run(async () => {
              const r = await call("extensions.new", { name, kind, language: lang });
              refresh("extensions.");
              setDone(r.dir);
            })
          }
        >
          {t("만들기", "Create")}
        </Button>
        <span className="sub mono">~/WeirExtensions/{name || "…"}</span>
      </div>
    </Dialog>
  );
}

function Install({ onClose }: { onClose: () => void }) {
  const [dir, setDir] = useState(""),
    [look, setLook] = useState<Json>(null),
    [busy, run] = useAction();
  const inspect = (d: string) =>
    run(async () => {
      setDir(d);
      setLook(await call("extensions.inspect", { dir: d }));
    });
  const x: Extension | undefined = look?.extension;
  return (
    <Dialog
      title={
        x
          ? t(`${x.title} ${x.version} 설치`, `Install ${x.title} ${x.version}`)
          : t("폴더에서 설치", "Install from a folder")
      }
      onClose={onClose}
    >
      {!x ? (
        <>
          <p>{t("extension.yml이 있는 폴더를 고르세요.", "Choose the folder that holds extension.yml.")}</p>
          <div className="row">
            <input
              type="text"
              className="mono"
              aria-label={t("폴더", "Folder")}
              value={dir}
              placeholder="~/WeirExtensions/deploy-event"
              onChange={(e) => setDir(e.target.value)}
            />
            <Button
              icon="folder"
              name={t("찾기", "Browse")}
              onClick={async () => {
                const d = await pickFolder();
                if (d) void inspect(d);
              }}
            />
          </div>
          <div>
            <Button kind="pri" busy={busy} disabled={!dir} onClick={() => inspect(dir)}>
              {t("살펴보기", "Look at it")}
            </Button>
          </div>
        </>
      ) : (
        <>
          <p>{x.description}</p>
          {look.installed && (
            <p className="sub">{t(`지금 설치된 버전: ${look.installed}`, `Installed now: ${look.installed}`)}</p>
          )}
          <Declared x={x} />
          <div className="row">
            <Button
              kind="pri"
              busy={busy}
              onClick={() =>
                run(async () => {
                  await call("extensions.install", { dir });
                  refresh("extensions.", "pipelines.");
                  toast(t("설치했습니다", "Installed"));
                  onClose();
                  go("extensions", x.name);
                })
              }
            >
              {t("허용하고 설치", "Allow and install")}
            </Button>
            <Button
              busy={busy}
              onClick={() =>
                run(async () => {
                  await call("extensions.develop", { dir });
                  refresh("extensions.");
                  onClose();
                  go("extensions", x.name);
                })
              }
            >
              {t("개발용으로 연결", "Follow for development")}
            </Button>
            <Button kind="ghost" onClick={onClose}>
              {t("그만두기", "Cancel")}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}
