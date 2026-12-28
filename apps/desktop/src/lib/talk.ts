import { useEffect, useRef, useState } from "react";
import { NOTHING, type Writing, hear } from "./agui";
import { listen, refresh, useCore } from "./core";
import type { Conversation } from "./types";

/** The longer of two views of the same answer is the newer one. */
const newer = (a: Writing, b: Writing): Writing => ({
  text: a.text.length >= b.text.length ? a.text : b.text,
  parts: a.parts.length >= b.parts.length ? a.parts : b.parts,
});

/** A conversation with one agent of a run, and the answer that is being written in it. */
export function useTalk(run: number, step: string, agent: string) {
  const { data, error } = useCore<Conversation>("talk.get", { run, step, agent });
  const heard = useRef(new Map<number, Writing>());
  const [, show] = useState(0);
  useEffect(() => {
    let frame = 0;
    const off = listen((e) => {
      if (e.type !== "talk" || e.run !== run) return;
      const next = hear(heard.current.get(e.message) ?? NOTHING, e.event);
      if (next) heard.current.set(e.message, next);
      else {
        heard.current.delete(e.message);
        refresh("talk.");
      }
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
  const last = data?.messages[data.messages.length - 1],
    pending = last?.status === "pending" ? last : undefined;
  const writing =
    pending && newer(heard.current.get(pending.id) ?? NOTHING, { text: pending.body, parts: pending.parts ?? [] });
  return { data, error, pending, writing };
}
