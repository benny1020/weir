// The core speaks English, in its errors, its checks and in what stopped a step. This says it in the person's language.
import { KO } from "./said.ko";
import { t } from "./words";

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** A `{}` that stands for a value, and not the braces of an example such as `result: {} }`. */
const HOLE = /\{\}(?! \})/;
export const templates = (from: Record<string, string>) =>
  Object.entries(from)
    .map(([en, ko]) => {
      const parts = en.split(HOLE);
      return { find: new RegExp(`^${parts.map(escaped).join("([^]*?)")}$`), ko, weight: parts.join("").length };
    })
    // The one with the most words of its own fits best.
    .sort((a, b) => b.weight - a.weight);
const known = templates(KO);

/** The sentence that fits best, and how much of it are words of its own. */
function whole(text: string): { ko: string; weight: number } | undefined {
  for (const { find, ko, weight } of known) {
    const m = find.exec(text);
    if (!m) continue;
    let n = 0;
    return { ko: ko.replace(new RegExp(HOLE, "g"), () => korean(m[++n] ?? "").text), weight };
  }
}
/** `sure` when the sentence was known, `rest` for a cause that is only of use to somebody who looks closer. */
function korean(text: string): { text: string; rest?: string; sure: boolean } {
  const all = whole(text);
  if (all && text.includes("\n")) return { text: all.ko, sure: true };
  if (text.includes("\n")) {
    // `who: what went wrong`, and below that what was printed.
    const at = text.split("\n")[0].indexOf(": "),
      of = at > 0 ? whole(text.slice(at + 2)) : undefined;
    if (of) return { text: `${text.slice(0, at)}: ${of.ko}`, sure: true };
    const lines = text.split("\n").map((l) => korean(l));
    return { text: lines.map((l) => l.text).join("\n"), sure: lines[0].sure };
  }
  // `what went wrong: why`, or `who: what went wrong`.
  for (let at = text.indexOf(": "); at > 0; at = text.indexOf(": ", at + 2)) {
    const [head, tail] = [text.slice(0, at), text.slice(at + 2)],
      first = whole(head);
    // `git is not installed: …` is that, and not some `git …: …`.
    if (first && first.weight > (all?.weight ?? 0)) return { text: first.ko, rest: tail, sure: true };
    const second = !all && whole(tail);
    if (second) return { text: `${head}: ${second.ko}`, sure: true };
  }
  return all ? { text: all.ko, sure: true } : { text, sure: false };
}

/** In the person's language as far as it is known, and otherwise as it came: it may be the words of an agent. */
export const said = (text: string) => {
  const { text: ko, rest } = korean(text);
  return t(rest ? `${ko} (${rest})` : ko, text);
};
/** For something that went wrong: a sentence for everybody, and the cause for those who want to look closer. */
export function explain(text: string): { text: string; more?: string } {
  const k = korean(text),
    plain = k.rest ? text.slice(0, -k.rest.length - 2) : text;
  return {
    text: t(k.sure ? k.text : "문제가 생겨 하지 못했습니다", plain.charAt(0).toUpperCase() + plain.slice(1)),
    more: (k.sure ? k.rest : t(text, "")) || undefined,
  };
}
