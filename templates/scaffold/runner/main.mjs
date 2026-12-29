// @ts-check
import { start } from "./weir.mjs";

/** @type {import("./weir.mjs").Runner} */
const echo = {
  async run({ system, prompt, schema, model, dir, write }) {
    const result = {
      title: "Echo",
      conclusion: prompt,
      body: prompt,
      decisions: [],
      risks: [],
      checks: [],
      files: [],
      questions: [],
      findings: [],
      verdict: "none",
    };
    return { result, session: null, tokens: 0 };
  },
};

start({ runners: { echo } });
