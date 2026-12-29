import { type RefObject, useEffect, useState } from "react";
import { call, refresh, toast, useAction } from "../lib/core";
import type { Extension, Json } from "../lib/types";
import { t } from "../lib/words";
import { Button, Form, Labelled } from "./parts";

/** Whether an extension has everything it needs to be called. */
export const isFilled = (x: Extension) =>
  x.secrets.every((s) => s.saved) &&
  Object.entries(x.settings).every(([k, f]) => f.type === "secret" || !f.required || (x.values[k] ?? "") !== "");
/** Whether there is anything to fill in. */
export const hasSettings = (x: Extension) => x.secrets.length > 0 || Object.keys(x.settings).length > 0;

/** An address that anybody on the way can read along with, but not one on this computer. */
const open = (url: string) => /^http:\/\/(?!(localhost|127\.0\.0\.1)(:|\/|$))/i.test(url);

/** Saves what was typed and is not saved yet. A page with a button of its own must not leave it behind. */
export type Unsaved = RefObject<(() => Promise<void>) | null>;

/**
 * What is filled in once for a whole extension: its settings and its secrets. Every pipeline that uses it gets them.
 * `at` is an address that is likely the right one.
 */
export function Fill({
  x,
  at,
  title,
  help,
  button,
  unsaved,
}: {
  x: Extension;
  at?: string;
  title?: string;
  help?: string;
  button?: string;
  unsaved?: Unsaved;
}) {
  const [values, setValues] = useState<Record<string, Json>>({ ...x.values, ...(at ? { url: at } : {}) }),
    [secrets, setSecrets] = useState<Record<string, string>>({}),
    [plain, setPlain] = useState(false),
    [busy, run] = useAction();
  const fields = Object.fromEntries(Object.entries(x.settings).filter(([, f]) => f.type !== "secret")),
    some = Object.keys(fields).length > 0,
    asks = open(String(values.url ?? "")) && values.url !== x.values.url,
    entered = Object.entries(secrets).filter(([, v]) => v),
    changed = entered.length > 0 || JSON.stringify(values) !== JSON.stringify(x.values);
  const store = async () => {
    // One without https that was saved before has had its yes.
    const yes = plain || values.url === x.values.url;
    if (some) await call("extensions.settings", { name: x.name, values, plain: yes });
    for (const [k, v] of entered) await call("secrets.set", { name: `${x.name}/${k}`, value: v });
    setSecrets({});
    refresh("extensions.", "secrets.", "repositories.");
  };
  useEffect(() => {
    if (!unsaved) return;
    unsaved.current = changed ? store : null;
    return () => {
      unsaved.current = null;
    };
  });
  if (!hasSettings(x)) return null;
  return (
    <section className="sect">
      <h3>{title ?? t("공통 설정", "Settings")}</h3>
      <p className="sub">
        {help ??
          t(
            "한 번만 채우면 이 확장을 쓰는 모든 파이프라인에 적용됩니다.",
            "Filled in once, for every pipeline that uses this extension.",
          )}
      </p>
      {some && <Form fields={fields} value={values} onChange={setValues} secrets={[]} />}
      {asks && (
        <label className="check note wait">
          <input type="checkbox" checked={plain} onChange={(e) => setPlain(e.target.checked)} />
          {t(
            "http:// 주소로는 토큰이 암호화되지 않고 전송됩니다. 내부 네트워크에서만 쓰는 주소임을 확인했습니다.",
            "Over http:// the token is sent unencrypted. I confirm that this address is only reachable inside our network.",
          )}
        </label>
      )}
      {x.secrets.map((s) => (
        <Labelled key={s.name} label={x.settings[s.name]?.title || s.name} help={x.settings[s.name]?.help}>
          <input
            type="password"
            autoComplete="off"
            value={secrets[s.name] ?? ""}
            placeholder={s.saved ? t("저장되어 있음", "Saved") : t("값을 넣으세요", "Enter the value")}
            onChange={(e) => setSecrets({ ...secrets, [s.name]: e.target.value })}
          />
        </Labelled>
      ))}
      <div className="row">
        <Button
          kind={button ? "pri" : undefined}
          busy={busy}
          disabled={!changed || (asks && !plain)}
          onClick={() =>
            run(async () => {
              await store();
              toast(t("저장했습니다. 비밀값은 키체인에 있습니다.", "Saved. Secrets are in the keychain."));
            })
          }
        >
          {button ?? t("저장", "Save")}
        </Button>
        {asks && !plain && (
          <span className="sub">{t("위의 확인란에 표시해야 합니다.", "The box above has to be ticked first.")}</span>
        )}
      </div>
    </section>
  );
}
