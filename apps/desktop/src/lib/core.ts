// The window talks to the core through one function and one stream. In the app
// that is Tauri; in a browser (weir serve) it is HTTP on this computer.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { explain } from "./said";
import type { Json } from "./types";

export const inApp = "__TAURI_INTERNALS__" in window;
const TOKEN = "weir-token";
/** The address that `weir serve` prints has the token in it. It is taken out at once, also in a tab that is open. */
const takeToken = () => {
  if (inApp || !/^#[0-9a-zA-Z-]{16,}$/.test(location.hash)) return false;
  sessionStorage.setItem(TOKEN, location.hash.slice(1));
  history.replaceState(null, "", "/");
  return true;
};
takeToken();
const headers = () => ({ "content-type": "application/json", "x-weir-token": sessionStorage.getItem(TOKEN) ?? "" });

export async function call<T = Json>(method: string, params: Json = {}): Promise<T> {
  if (inApp) {
    const { invoke } = await import("@tauri-apps/api/core");
    try {
      return await invoke<T>("call", { method, params });
    } catch (error) {
      throw new Error(String(error));
    }
  }
  const response = await fetch("/api/call", {
    method: "POST",
    headers: headers(),
    body: JSON.stringify({ method, params }),
  });
  if (response.status === 403) throw new Error("Open the address that `weir serve` printed.");
  const body = await response.json();
  if (body.error) throw new Error(body.error);
  return body.ok;
}

type Event = { type: string; run?: number; step_run?: number; [key: string]: Json };
const listeners = new Set<(event: Event) => void>();
export const listen = (fn: (event: Event) => void) => {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
};
const tell = (event: Event) => listeners.forEach((fn) => fn(event));

async function follow() {
  if (inApp) {
    const { invoke, Channel } = await import("@tauri-apps/api/core");
    const channel = new Channel<Event>();
    channel.onmessage = tell;
    await invoke("listen", { channel });
    return;
  }
  for (;;) {
    try {
      const response = await fetch("/api/events", { headers: headers() });
      if (response.status === 403) return;
      const reader = response.body!.pipeThrough(new TextDecoderStream()).getReader();
      for (let rest = ""; ;) {
        const { value, done } = await reader.read();
        if (done) break;
        const lines = (rest + value).split("\n");
        rest = lines.pop()!;
        for (const line of lines) if (line) tell(JSON.parse(line));
      }
    } catch {
      /* the core was restarted */
    }
    await new Promise((r) => setTimeout(r, 1000));
    tell({ type: "all" });
  }
}
void follow();

// A small cache: one copy of each answer, shared by every place that shows it.
interface Slot {
  data?: Json;
  error?: string;
  busy?: Promise<void>;
  again?: boolean;
  subs: Set<() => void>;
  snap: { data?: Json; error?: string };
}
const slots = new Map<string, Slot>();
const slot = (key: string) => {
  let s = slots.get(key);
  if (!s) slots.set(key, (s = { subs: new Set(), snap: {} }));
  return s;
};
function load(key: string): Promise<void> {
  const s = slot(key);
  if (s.busy) {
    s.again = true;
    return s.busy;
  }
  const [method, params] = JSON.parse(key);
  s.busy = call(method, params)
    .then(
      (data) => {
        s.snap = { data };
      },
      (error) => {
        // A page that could not be filled must not just keep turning.
        if (!s.snap.data && s.snap.error !== error.message) wrong(error);
        s.snap = { ...s.snap, error: error.message };
      },
    )
    .then(() => {
      s.busy = undefined;
      s.subs.forEach((fn) => fn());
      if (s.again) {
        s.again = false;
        return load(key);
      }
    });
  return s.busy;
}
/** Read again whatever starts with one of these names and is on screen. */
export function refresh(...names: string[]) {
  const all: Promise<void>[] = [];
  for (const [key, s] of slots) {
    if (!names.length || names.some((n) => key.startsWith(`["${n}`))) {
      if (s.subs.size) all.push(load(key));
      else slots.delete(key);
    }
  }
  return Promise.all(all);
}
const pending = new Set<string>();
let timer = 0;
const soon = (...names: string[]) => {
  names.forEach((n) => pending.add(n));
  timer ||= window.setTimeout(() => {
    timer = 0;
    const list = [...pending];
    pending.clear();
    refresh(...list);
  }, 40);
};
listen((event) => {
  if (event.type === "run" || event.type === "chat") soon("runs.", "talk.", "waits.", "overview", "pipelines.list");
  else if (event.type === "inbox") soon("runs.list", "waits.", "overview");
  else if (event.type === "trigger") soon("pipelines.");
  else if (event.type === "all") soon("");
});

// The files can be changed without the window, by hand or by an agent that was asked to.
window.addEventListener("focus", () => soon("pipelines.", "agents.", "rules.", "repositories.", "overview"));

export function useCore<T = Json>(method: string | null, params: Json = {}): { data?: T; error?: string } {
  const key = method === null ? null : JSON.stringify([method, params]);
  const subscribe = useCallback(
    (fn: () => void) => {
      if (!key) return () => {};
      const s = slot(key);
      s.subs.add(fn);
      if (!s.snap.data && !s.busy) void load(key);
      return () => {
        s.subs.delete(fn);
      };
    },
    [key],
  );
  const read = useCallback(() => (key ? slot(key).snap : EMPTY), [key]);
  return useSyncExternalStore(subscribe, read);
}
const EMPTY = {};

/** Something typed but not saved yet. It is still there when the person comes back to the page. */
const kept = new Map<string, Json>();
export const keep = (key: string, value: Json) => void kept.set(key, value);
export const forget = (key: string) => void kept.delete(key);
export const recall = (key: string) => kept.get(key);
export function useKept<T>(key: string, start: T): [T, (value: T | ((before: T) => T)) => void] {
  const [value, set] = useState<T>(() => kept.get(key) ?? start);
  const change = useCallback(
    (next: T | ((before: T) => T)) => {
      // What is kept, and not what was on screen when the person pressed: two quick presses both count.
      const now = typeof next === "function" ? (next as (before: T) => T)(kept.get(key) ?? start) : next;
      keep(key, now);
      set(now);
    },
    [key],
  );
  return [value, change];
}

/** Runs an action, holds the button while it works and shows what went wrong. A form can show that itself. */
export function useAction(onWrong?: (error: Error) => void) {
  const [busy, setBusy] = useState(false),
    tell = useLatest(onWrong);
  const run = useCallback(async <T>(fn: () => Promise<T>): Promise<T | undefined> => {
    setBusy(true);
    // What went wrong the last time is over when somebody tries again.
    closeBad();
    try {
      return await fn();
    } catch (error) {
      (tell.current ?? wrong)(error as Error);
      return undefined;
    } finally {
      setBusy(false);
    }
  }, []);
  return [busy, run] as const;
}

export interface Toast {
  id: number;
  text: string;
  kind: "ok" | "bad";
  /** The cause, for somebody who looks closer. */
  more?: string;
  action?: { name: string; run: () => void };
}
let toasts: Toast[] = [];
const toastSubs = new Set<() => void>();
export function toast(text: string, kind: Toast["kind"] = "ok", action?: Toast["action"], more?: string) {
  const id = Date.now() + Math.random();
  toasts = [...toasts.slice(-3).filter((x) => x.text !== text), { id, text, kind, action, more }];
  toastSubs.forEach((f) => f());
  setTimeout(() => closeToast(id), kind === "bad" || action ? 9000 : 3500);
}
export const closeToast = (id: number) => {
  toasts = toasts.filter((t) => t.id !== id);
  toastSubs.forEach((f) => f());
};
/** Shows an error of the core in the person's language. */
export const wrong = (error: Error) => {
  const { text, more } = explain(error.message);
  toast(text, "bad", undefined, more);
};
const closeBad = () => toasts.filter((x) => x.kind === "bad").forEach((x) => closeToast(x.id));
export const useToasts = () =>
  useSyncExternalStore(
    (f) => {
      toastSubs.add(f);
      return () => {
        toastSubs.delete(f);
      };
    },
    () => toasts,
  );

/** Where the person was when the window closed. It opens there again. */
const LAST = "weir-place";
if (location.hash.length < 3) {
  const last = localStorage.getItem(LAST);
  if (last?.startsWith("#/")) history.replaceState(null, "", last);
}
/** Where the person is: `#/runs/12`. The back button works. */
const readRoute = () => location.hash.replace(/^#\/?/, "").split("/").filter(Boolean).map(decodeURIComponent);
let route = readRoute();
const routeSubs = new Set<() => void>();
window.addEventListener("hashchange", () => {
  if (takeToken()) return location.reload();
  route = readRoute();
  // Except for what was said about the way here.
  toasts.filter((x) => Date.now() - x.id > 600).forEach((x) => closeToast(x.id));
  if (location.hash.startsWith("#/")) localStorage.setItem(LAST, location.hash);
  routeSubs.forEach((f) => f());
});
export const go = (...path: (string | number)[]) => {
  location.hash = "/" + path.map((p) => encodeURIComponent(String(p))).join("/");
};
export const useRoute = () =>
  useSyncExternalStore(
    (f) => {
      routeSubs.add(f);
      return () => {
        routeSubs.delete(f);
      };
    },
    () => route,
  );

export const useTick = (ms: number, on = true) => {
  const [n, set] = useState(0);
  useEffect(() => {
    if (!on) return;
    const t = setInterval(() => set((x) => x + 1), ms);
    return () => clearInterval(t);
  }, [ms, on]);
  return n;
};
export const useLatest = <T>(value: T) => {
  const ref = useRef(value);
  ref.current = value;
  return ref;
};

export async function openUrl(url: string) {
  if (!/^https:\/\//.test(url)) return;
  if (inApp) await (await import("@tauri-apps/plugin-opener")).openUrl(url);
  else window.open(url, "_blank", "noopener");
}
export async function pickFolder(): Promise<string | null> {
  if (inApp) return (await (await import("@tauri-apps/plugin-dialog")).open({ directory: true })) as string | null;
  return window.prompt("Folder");
}
export async function pickFile(extensions: string[]): Promise<string | null> {
  return inApp
    ? ((await (await import("@tauri-apps/plugin-dialog")).open({ filters: [{ name: "Weir", extensions }] })) as
        string | null)
    : null;
}
export async function pickTarget(name: string): Promise<string | null> {
  return inApp ? await (await import("@tauri-apps/plugin-dialog")).save({ defaultPath: name }) : null;
}
/** Lets the person save a text as a file. */
export async function saveText(name: string, text: string, type = "text/plain") {
  if (!inApp) return download(name, text, type);
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("save_text", { name, text }).catch((e) => wrong(new Error(String(e))));
}
export function download(name: string, body: BlobPart, type = "text/plain") {
  const a = Object.assign(document.createElement("a"), {
    href: URL.createObjectURL(new Blob([body], { type })),
    download: name,
  });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

/** Shows a whole run with prepared answers. */
export const startDemo = async (example?: string) => {
  const r = await call("demo", { example });
  go("runs", r.run);
};
