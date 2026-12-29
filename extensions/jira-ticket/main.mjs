import { extension, http } from "./weir.mjs";

/** Jira Cloud sends rich text as a tree. Agents need plain text. */
export function plain(node) {
  if (!node) return "";
  if (typeof node === "string") return node;
  if (node.type === "text") return node.text;
  if (node.type === "hardBreak") return "\n";
  const inner = (node.content ?? []).map(plain).join("");
  return (
    {
      paragraph: `${inner}\n\n`,
      heading: `${"#".repeat(node.attrs?.level ?? 1)} ${inner}\n\n`,
      listItem: `- ${inner.trim()}\n`,
      codeBlock: `\`\`\`\n${inner}\n\`\`\`\n\n`,
    }[node.type] ?? inner
  );
}
/** The token goes there with every question, so nobody may read along. */
function safe(site) {
  const { protocol, hostname, username } = new URL(site);
  const here = ["localhost", "127.0.0.1"].includes(hostname);
  if (username || !(protocol === "https:" || (protocol === "http:" && here)))
    throw new Error("the address of Jira has to start with https://");
  return site;
}
const quoted = (text) => `"${String(text).replace(/["\\]/g, "\\$&")}"`;

extension({
  async "poll:ticket"({ config, secrets, emit, dry_run }) {
    if (dry_run && config.site === "example") {
      emit({
        id: "ORDER-1:Ready",
        data: { key: "ORDER-1", summary: "Example", description: "", url: "" },
      });
      return {};
    }
    if (!secrets.JIRA_TOKEN) throw new Error("save JIRA_TOKEN for this extension first");
    const site = safe(config.site).replace(/\/+$/, "");
    const jql =
      [`project = ${quoted(config.project)}`, `status = ${quoted(config.status)}`, config.jql && `(${config.jql})`]
        .filter(Boolean)
        .join(" AND ") + " ORDER BY updated DESC";
    const authorization = config.email
      ? `Basic ${Buffer.from(`${config.email}:${secrets.JIRA_TOKEN}`).toString("base64")}`
      : `Bearer ${secrets.JIRA_TOKEN}`;
    const cloud = /\.atlassian\.net$/.test(new URL(site).host);
    const fields = "summary,description,status";
    const url = cloud
      ? `${site}/rest/api/3/search/jql?maxResults=50&fields=${fields}&jql=${encodeURIComponent(jql)}`
      : `${site}/rest/api/2/search?maxResults=50&fields=${fields}&jql=${encodeURIComponent(jql)}`;
    const { issues = [] } = await http(url, {
      headers: { authorization, accept: "application/json" },
    });
    for (const issue of issues) {
      // Ticket and status, not the time it was updated: a new comment must not start another run.
      emit({
        id: `${issue.key}:${issue.fields.status.name}`,
        data: {
          key: issue.key,
          summary: issue.fields.summary,
          description: plain(issue.fields.description).trim() || issue.fields.summary,
          url: `${site}/browse/${issue.key}`,
        },
      });
    }
    return {};
  },
});
