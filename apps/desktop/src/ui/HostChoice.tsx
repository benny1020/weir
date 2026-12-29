import { useCore } from "../lib/core";
import type { Extension, ExtensionList, Hosts } from "../lib/types";
import { particle, t } from "../lib/words";
import { Fill, isFilled } from "./Fill";
import { Labelled, Loading } from "./parts";

/** Where a repository sends its changes: found by its address, or chosen. */
export function HostChoice({ hosts, value, onChange }: { hosts: Hosts; value: string; onChange: (v: string) => void }) {
  const { data } = useCore<ExtensionList>("extensions.list");
  if (!data) return <Loading />;
  const title = (name?: string | null) => hosts.all.find((h) => h.name === name)?.title,
    chosen = data.extensions.find((x) => x.name === (value || hosts.found));
  return (
    <>
      <Labelled
        label={t("코드 저장소", "Code host")}
        help={t("파이프라인의 PR 스텝이 여기로 갑니다.", "The pull request steps of a pipeline go here.")}
      >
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
      <p className="sub">{where(hosts, value, title(value || hosts.found))}</p>
      {chosen && <Ready key={chosen.name} x={chosen} hosts={hosts} />}
    </>
  );
}

function where({ server, project }: Hosts, value: string, title?: string) {
  if (value === "none") return t("PR 스텝은 건너뜁니다.", "The pull request steps are skipped.");
  if (!server)
    return t(
      "원격 저장소(origin)가 없어 PR 스텝은 건너뜁니다.",
      "There is no remote called origin, so the pull request steps are skipped.",
    );
  if (!title)
    return t(
      `${server}${particle(server, "이", "가")} 어떤 저장소인지 알 수 없습니다. 고르지 않으면 PR 스텝은 건너뜁니다.`,
      `It is not known what ${server} is. The pull request steps are skipped until you choose.`,
    );
  return t(`${server}의 ${project}에 PR을 만듭니다.`, `Pull requests go to ${project} on ${server}.`);
}

/** What the extension still needs before it can open the first one. */
function Ready({ x, hosts }: { x: Extension; hosts: Hosts }) {
  const known = !x.settings.url || hosts.found === x.name;
  if (known && isFilled(x)) return null;
  return (
    <div className="card" style={{ padding: 16 }}>
      <Fill
        x={x}
        title={t(`${x.title} 연결`, `Connect ${x.title}`)}
        at={known || !hosts.server ? undefined : `https://${hosts.server}`}
      />
    </div>
  );
}
