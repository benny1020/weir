import { type ReactNode, useEffect } from "react";
import { go, inApp, listen, toast, useCore, useRoute } from "./lib/core";
import type { Json } from "./lib/types";
import { setLanguage, t, useLanguage, statusWord } from "./lib/words";
import { AgentsPage } from "./pages/Agents";
import { EditorPage } from "./pages/Editor";
import { ExtensionsPage } from "./pages/Extensions";
import { InboxPage } from "./pages/Inbox";
import { PipelinesPage } from "./pages/Pipelines";
import { RepositoryPage } from "./pages/Repositories";
import { ReviewPage } from "./pages/Review";
import { RuleDialog } from "./pages/Rule";
import { RunPage } from "./pages/Run";
import { RunsPage } from "./pages/Runs";
import { SettingsPage } from "./pages/Settings";
import { SetupPage } from "./pages/Setup";
import { StartPage } from "./pages/Start";
import { Icon, type IconName } from "./ui/icons";
import { Loading, Problem, Toasts } from "./ui/parts";

const Nav = ({
  to,
  icon,
  name,
  badge,
  on,
}: {
  to: string;
  icon: IconName;
  name: string;
  badge?: number;
  on: boolean;
}) => (
  <a className="nav" href={`#/${to}`} aria-current={on ? "page" : undefined} title={name}>
    <Icon name={icon} size={17} />
    <span className="cut">{name}</span>
    {!!badge && <b>{badge}</b>}
  </a>
);

/** A desktop message when someone has to decide, unless the window is already in front. */
let missed: { title: string; to: () => void } | null = null;
window.addEventListener("focus", () => {
  if (missed) toast(missed.title, "ok", { name: t("열기", "Open"), run: missed.to });
  missed = null;
});
listen((e) => {
  const open = () => (e.pipeline ? go("pipelines", e.pipeline) : go(e.wait ? "inbox" : "runs", e.wait ?? e.run!));
  if (e.type === "notify" && e.desktop !== false && !document.hasFocus()) missed = { title: e.title, to: open };
  if (
    e.type !== "notify" ||
    e.desktop === false ||
    inApp ||
    document.hasFocus() ||
    !("Notification" in window) ||
    Notification.permission !== "granted"
  )
    return;
  const n = new Notification(e.title, {
    body:
      e.kind === "waiting"
        ? e.wait
          ? t("결정을 기다립니다", "Waiting for you")
          : t("다른 곳에서 할 일을 기다립니다", "Waits for something elsewhere")
        : e.kind === "trigger"
          ? t("새 일을 가져오지 못하고 있습니다", "New work cannot be fetched")
          : e.kind === "failed"
            ? t("실패했습니다", "Failed")
            : t("끝났습니다", "Finished"),
  });
  n.onclick = () => {
    window.focus();
    open();
  };
});

export function App() {
  useLanguage();
  const { data, error } = useCore<Json>("overview"),
    [page = "inbox", id, sub, who] = useRoute();
  useEffect(() => {
    if (data) setLanguage(data.language);
  }, [data?.language]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "n") {
        e.preventDefault();
        go("start");
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  if (error && !data)
    return (
      <div className="app">
        <Problem text={error} />
      </div>
    );
  if (!data)
    return (
      <div className="app">
        <Loading />
      </div>
    );
  if (!data.ready || page === "setup")
    return (
      <>
        <div className="drag" data-tauri-drag-region />
        <SetupPage first={!data.ready} />
        <Toasts />
      </>
    );
  const pages: Record<string, () => ReactNode> = {
    inbox: () => (id ? <ReviewPage key={id} id={Number(id)} /> : <InboxPage />),
    start: () => <StartPage pipeline={id} />,
    runs: () => (id ? <RunPage key={id} id={Number(id)} step={sub} agent={who} /> : <RunsPage key="all" />),
    history: () => <RunsPage key={id} pipeline={id} />,
    pipelines: () => (id ? <EditorPage key={id} id={id} /> : <PipelinesPage />),
    agents: () => <AgentsPage id={id} />,
    extensions: () => <ExtensionsPage name={id} />,
    repositories: () => <RepositoryPage key={id ?? "new"} id={id} />,
    settings: () => <SettingsPage tab={id} />,
  };
  const colors: Record<string, string> = {
    running: "run",
    queued: "run",
    sleeping: "run",
    waiting: "wait",
    failed: "bad",
    done: "ok",
  };
  return (
    <div className="app">
      <div className="drag" data-tauri-drag-region />
      <nav className="side" aria-label={t("메뉴", "Menu")}>
        <div className="brand">
          <span>
            <Icon name="logo" size={17} width={2.25} />
          </span>
          <b className="cut">{data.name || "Weir"}</b>
        </div>
        <button
          type="button"
          className="btn pri new"
          style={{ marginBottom: 8, position: "relative", zIndex: 2 }}
          onClick={() => go("start")}
        >
          <Icon name="plus" size={15} width={2.25} />
          <span>{t("새 업무", "New work")}</span>
        </button>
        <Nav to="inbox" icon="inbox" name={t("내 할 일", "For you")} badge={data.waiting} on={page === "inbox"} />
        <Nav to="runs" icon="play" name={t("실행", "Runs")} on={["runs", "history"].includes(page)} />
        <Nav to="pipelines" icon="flow" name={t("파이프라인", "Pipelines")} on={page === "pipelines"} />
        <Nav to="agents" icon="bot" name={t("에이전트", "Agents")} on={page === "agents"} />
        <Nav to="extensions" icon="blocks" name={t("확장", "Extensions")} on={page === "extensions"} />
        <h2>{t("레포지토리", "Repositories")}</h2>
        <div
          className="scroll"
          style={{ minHeight: 0, display: "flex", flexDirection: "column", gap: 3, padding: 2, margin: -2 }}
        >
          {data.repositories.map((r: Json) => (
            <a
              key={r.id}
              className="nav"
              href={`#/repositories/${r.id}`}
              aria-current={page === "repositories" && id === r.id ? "page" : undefined}
              title={r.name}
            >
              <i className={`dot ${colors[r.status] ?? ""}`} title={r.status && statusWord(r.status)} />
              <span className="cut">{r.name ?? r.id}</span>
            </a>
          ))}
          <a className="nav" href="#/repositories">
            <Icon name="plus" size={16} />
            <span>{t("추가", "Add")}</span>
          </a>
        </div>
        <span style={{ flex: 1 }} />
        {!data.leads && (
          <p className="note wait">{t("다른 Weir가 실행을 맡고 있습니다", "Another Weir is moving the runs")}</p>
        )}
        <Nav to="settings" icon="gear" name={t("설정", "Settings")} on={page === "settings"} />
      </nav>
      <main className="main">{(pages[page] ?? pages.inbox)()}</main>
      <RuleDialog />
      <Toasts />
    </div>
  );
}
/** Plays prepared answers through a pipeline: the team standard, or the example of a template. */
