import { useState } from "react";
import { useCore } from "../lib/core";
import type { Extension, ExtensionList, Hosts } from "../lib/types";
import { particle, t } from "../lib/words";
import { Fill, hasSettings, isFilled, type Unsaved } from "./Fill";
import { Labelled, Loading } from "./parts";

/** What a host calls a change that somebody else is to look at. */
const REQUEST: Record<string, [string, string]> = { gitlab: ["MR", "Merge requests"] };

/** Where a repository sends its changes: found by its address, or chosen. */
export function HostChoice({
  hosts,
  value,
  onChange,
  unsaved,
}: {
  hosts: Hosts;
  value: string;
  onChange: (v: string) => void;
  unsaved: Unsaved;
}) {
  const { data } = useCore<ExtensionList>("extensions.list");
  if (!data) return <Loading />;
  const name = value || hosts.found,
    title = (name?: string | null) => hosts.all.find((h) => h.name === name)?.title,
    chosen = data.extensions.find((x) => x.name === name),
    [ready, says] = where(
      { ...hosts, server: (chosen && isFilled(chosen) && linked(chosen, hosts)) || hosts.server },
      value,
      name,
      title(name),
    );
  return (
    <>
      <Labelled label={t("코드 저장소", "Code host")}>
        <select value={value} onChange={(e) => onChange(e.target.value)}>
          <option value="">
            {hosts.found
              ? t(`자동 (${title(hosts.found)})`, `Automatic (${title(hosts.found)})`)
              : t("자동 (찾지 못함)", "Automatic (not found)")}
          </option>
          {hosts.all.map((h) => (
            <option key={h.name} value={h.name}>
              {h.title}
            </option>
          ))}
          <option value="none">{t("쓰지 않음", "None")}</option>
        </select>
      </Labelled>
      <p className={ready ? "sub" : "note wait"}>{says}</p>
      {chosen && hasSettings(chosen) && <Connection key={chosen.name} x={chosen} hosts={hosts} unsaved={unsaved} />}
    </>
  );
}

/** The server that an extension is set up for, or nothing while that is not said. */
function linked(x: Extension, hosts: Hosts): string {
  const url = String(x.values.url ?? "");
  if (!URL.canParse(url)) return "";
  const at = new URL(url).hostname;
  // The address that comes with the extension is not the one of a self-hosted server, whatever its name is.
  return at === hosts.server || url !== String(x.settings.url?.default ?? "") ? at : "";
}

/** Whether pull requests go anywhere, and where. */
function where(
  { server, project }: Hosts,
  value: string,
  name: string | null,
  title: string | undefined,
): [boolean, string] {
  if (value === "none") return [true, t("PR 스텝은 건너뜁니다.", "The pull request steps are skipped.")];
  if (!server)
    return [
      false,
      t(
        "이 폴더에 원격 저장소(origin)가 없습니다. 연결하기 전에는 PR 스텝을 건너뜁니다.",
        "This folder has no remote called origin. Until it has one, the pull request steps are skipped.",
      ),
    ];
  if (!title)
    return [
      false,
      t(
        `${server}${particle(server, "이", "가")} GitHub인지 GitLab인지 알 수 없습니다. 위에서 골라 주세요. 고르기 전에는 PR 스텝을 건너뜁니다.`,
        `We cannot tell whether ${server} is GitHub or GitLab. Choose above. Until then the pull request steps are skipped.`,
      ),
    ];
  const [ko, en] = REQUEST[name ?? ""] ?? ["PR", "Pull requests"];
  return [true, t(`${server}의 ${project}에 ${ko}을 만듭니다.`, `${en} go to ${project} on ${server}.`)];
}

/** What the extension needs before it can open the first one, and one line once it has it. */
function Connection({ x, hosts, unsaved }: { x: Extension; hosts: Hosts; unsaved: Unsaved }) {
  const [edit, setEdit] = useState(false),
    url = String(x.values.url ?? ""),
    at = linked(x, hosts),
    known = !x.settings.url || !hosts.server || !!at;
  if (known && isFilled(x) && !edit) {
    return (
      <>
        <p className="row sub">
          <i className="dot ok" />
          <span className="cut">{t(`${x.title} 연결 저장됨: ${url}`, `${x.title} is set up: ${url}`)}</span>
          <button type="button" className="link" onClick={() => setEdit(true)}>
            {t("고치기", "Change")}
          </button>
        </p>
        {at && hosts.server && at !== hosts.server && (
          <p className="note">
            {t(
              `Git 주소는 ${hosts.server}입니다. 같은 ${x.title}이면 그대로 두세요. 다르면 연결을 고치세요.`,
              `The Git address is ${hosts.server}. If that is the same ${x.title}, leave it. If not, change the connection.`,
            )}
          </p>
        )}
      </>
    );
  }
  return (
    <div className="card" style={{ padding: 16 }}>
      <Fill
        key={JSON.stringify(x.values)}
        x={x}
        title={t(`${x.title} 연결`, `Connect ${x.title}`)}
        help={t(
          `한 번만 넣으면 이 ${x.title}을 쓰는 모든 레포지토리에 적용됩니다.`,
          `Enter it once. Every repository on this ${x.title} uses it.`,
        )}
        button={t(`${x.title} 연결`, `Connect ${x.title}`)}
        at={known || !hosts.server ? undefined : `https://${hosts.server}`}
        unsaved={unsaved}
      />
    </div>
  );
}
