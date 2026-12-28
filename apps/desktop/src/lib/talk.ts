import { useEffect, useMemo, useRef, useState } from "react";
import { NOTHING, type Writing, hear } from "./agui";
import { listen, refresh, useCore } from "./core";
import type { Conversation } from "./types";

/** Two views of the same answer put together. Either can be a little behind the other. */
const both = (a: Writing, b: Writing = NOTHING): Writing => {
  const [long, short] = a.parts.length >= b.parts.length ? [a.parts, b.parts] : [b.parts, a.parts];
  return {
    text: a.text.length >= b.text.length ? a.text : b.text,
    parts: long.map((p, i) => (p.ok === undefined && short[i]?.ok !== undefined ? short[i] : p)),
  };
};

/** A conversation with one agent of a run, and the answer that is being written in it. */
export function useTalk(run: number, step: string, agent: string) {
  const { data, error } = useCore<Conversation>("talk.get", { run, step, agent });
  const heard = useRef(new Map<number, Writing>());
  const [, show] = useState(0);
  const last = data?.messages[data.messages.length - 1],
    pending = last?.status === "pending" ? last : undefined;
  // A window that is opened in the middle begins with what the core has already, and goes on from there.
  useMemo(() => {
    if (pending)
      heard.current.set(
        pending.id,
        both({ text: pending.body, parts: pending.parts ?? [] }, heard.current.get(pending.id)),
      );
  }, [pending]);
  useEffect(() => {
    let frame = 0;
    const off = listen((e) => {
      if (e.type !== "talk" || e.run !== run) return;
      const next = hear(heard.current.get(e.message) ?? NOTHING, e.event);
      if (next) heard.current.set(e.message, next);
      else refresh("talk.");
      // Many words can arrive within one picture on the screen.
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        show((n) => n + 1);
      });
    });
    return () => {
      off();
      cancelAnimationFrame(frame);
    };
  }, [run]);
  return { data, error, pending, writing: pending && heard.current.get(pending.id) };
}
