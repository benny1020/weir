// An answer arrives as the events of AG-UI (https://docs.ag-ui.com). This keeps what they add up to.
import type { Json, Part } from "./types";

export interface Writing {
  text: string;
  parts: Part[];
}
export const NOTHING: Writing = { text: "", parts: [] };

/** Adds one event. Gives back null when an earlier one was missed and the whole has to be read again. */
export function hear(w: Writing, e: Json): Writing | null {
  const at = e.metadata?.at ?? 0;
  const put = (part: Part) => {
    if (at > w.parts.length) return null;
    const parts = w.parts.slice();
    parts[at] = part;
    return { ...w, parts };
  };
  const change = (part: Partial<Part>) => ({
    ...w,
    parts: w.parts.map((p) => (p.id && p.id === e.toolCallId ? { ...p, ...part } : p)),
  });
  switch (e.type) {
    case "TEXT_MESSAGE_CONTENT":
      // Where the new text begins, so that hearing it twice does no harm.
      return at > w.text.length ? null : { ...w, text: w.text.slice(0, at) + e.delta };
    case "TEXT_MESSAGE_CHUNK":
      return put({ kind: "say", text: e.delta });
    case "REASONING_MESSAGE_CHUNK":
      return put({ kind: "think", text: e.delta });
    case "TOOL_CALL_START":
      return put({ kind: "tool", id: e.toolCallId, text: e.toolCallName });
    case "TOOL_CALL_ARGS":
      return change({ text: JSON.parse(e.delta).text });
    case "TOOL_CALL_RESULT":
      return w.parts.some((p) => p.id === e.toolCallId)
        ? change({ ok: e.metadata?.ok !== false, result: e.content })
        : null;
    default:
      return w;
  }
}
