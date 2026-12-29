// Both languages stand side by side where they are used: `t("저장", "Save")`.
// Leaving one out does not compile.
import { useSyncExternalStore } from "react";

let ko = true;
const subs = new Set<() => void>();
export const setLanguage = (language: string) => {
  const next = language !== "en";
  document.documentElement.lang = next ? "ko" : "en";
  if (next !== ko) {
    ko = next;
    subs.forEach((f) => f());
  }
};
export const useLanguage = () =>
  useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => {
        subs.delete(f);
      };
    },
    () => ko,
  );
export const t = (korean: string, english: string) => (ko ? korean : english);
export const pickWord = (pair: { ko: string; en: string }) => (ko ? pair.ko : pair.en);

/** The right particle for a Korean word: `particle(name, "을", "를")`. */
export function particle(word: string, closed: string, open: string) {
  const last = word.replace(/["'`”’)\]]+$/, "").slice(-1),
    code = last.charCodeAt(0),
    korean = code >= 0xac00 && code <= 0xd7a3;
  const ends = korean ? (code - 0xac00) % 28 > 0 : /[013678lmnr]/i.test(last),
    // After ㄹ it is "로": 서울로, v1로.
    soft = closed.startsWith("으로") && (korean ? (code - 0xac00) % 28 === 8 : /[178lr]/i.test(last));
  return ends && !soft ? closed : open;
}
export const with_ = (word: string, closed: string, open: string) => word + particle(word, closed, open);

export function ago(iso: string | null | undefined): string {
  if (!iso) return "";
  const s = (Date.now() - Date.parse(iso)) / 1000,
    past = s >= 0,
    n = Math.abs(s);
  const [v, k, e] =
    n < 60
      ? [0, "", ""]
      : n < 3600
        ? [Math.round(n / 60), "분", "min"]
        : n < 86400
          ? [Math.round(n / 3600), "시간", "h"]
          : [Math.round(n / 86400), "일", "d"];
  if (!v) return past ? t("방금", "just now") : t("곧", "soon");
  return past ? t(`${v}${k} 전`, `${v} ${e} ago`) : t(`${v}${k} 남음`, `${v} ${e} left`);
}
export function span(from: string, to?: string | null): string {
  const s = Math.max(0, ((to ? Date.parse(to) : Date.now()) - Date.parse(from)) / 1000);
  if (s < 60) return t(`${Math.round(s)}초`, `${Math.round(s)} s`);
  if (s < 3600) return t(`${Math.floor(s / 60)}분`, `${Math.floor(s / 60)} min`);
  return t(
    `${Math.floor(s / 3600)}시간 ${Math.floor((s % 3600) / 60)}분`,
    `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`,
  );
}
export const money = (usd: number) => (usd ? `$${usd < 10 ? usd.toFixed(2) : usd.toFixed(1)}` : "$0");
export const count = (n: number) =>
  n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n);
export const clock = (iso: string) =>
  new Date(iso).toLocaleTimeString(ko ? "ko-KR" : "en-US", { hour: "2-digit", minute: "2-digit", hour12: false });
export const statusWord = (s: string) =>
  (
    ({
      queued: t("순서 기다림", "Queued"),
      running: t("일하는 중", "Working"),
      waiting: t("내 차례", "Your turn"),
      sleeping: t("기다리는 중", "Waiting"),
      paused: t("일시 정지", "Paused"),
      done: t("완료", "Done"),
      failed: t("실패", "Failed"),
      rejected: t("반려", "Rejected"),
      stopped: t("중단", "Stopped"),
    }) as Record<string, string>
  )[s] ?? s;
export const statusKind = (s: string) =>
  (
    ({ running: "run", queued: "run", sleeping: "run", waiting: "wait", done: "ok", failed: "bad" }) as Record<
      string,
      string
    >
  )[s] ?? "";
