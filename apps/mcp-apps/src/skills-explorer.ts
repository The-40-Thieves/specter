import { App } from "@modelcontextprotocol/ext-apps";
import { applyHostContext, bindHostContext, esc } from "./shared";

interface SkillFileEntry {
  uri: string;
  digest: string;
  size: number;
}

interface SkillEntry {
  uri: string;
  name: string;
  description: string;
  resources: SkillFileEntry[] | "dynamic";
}

interface SkillsPayload {
  source?: string;
  extension?: string;
  directory_read?: boolean;
  skills?: SkillEntry[];
  selected_uri?: string;
  selected_content?: string;
}

interface ReadSkillResult {
  uri?: string;
  content?: string;
  digest?: string;
  size?: number;
  verified?: boolean;
}

const root = document.getElementById("root")!;
const app = new App({ name: "Specter Skills Explorer", version: "0.2.0" }, {});
let latestPayload: SkillsPayload | undefined;
let selectedUri = "";
let selectedContent = "";
let selectedVerified: boolean | undefined;
let statusNote = "";

function render(data: SkillsPayload | undefined): void {
  latestPayload = data;
  if (!data) {
    root.innerHTML = `<div class="card"><h1>Specter Skills Explorer</h1><p class="muted">No skill catalog received yet.</p></div>`;
    return;
  }
  const caps = app.getHostCapabilities();
  const canCall = Boolean(caps?.serverTools);
  const canAttach = Boolean(caps?.updateModelContext);
  const canMessage = Boolean(caps?.message);

  const cards = (data.skills ?? [])
    .map((s) => {
      const files = Array.isArray(s.resources) ? s.resources : [];
      const fileRows = files
        .map(
          (f) => `<div class="file-row">
            <div>
              <code>${esc(f.uri)}</code>
              <div class="muted">${f.size} B · <code>${esc(f.digest.slice(0, 22))}…</code></div>
            </div>
            ${canCall ? `<button type="button" class="btn secondary read-btn" data-uri="${esc(f.uri)}">Read</button>` : ""}
          </div>`,
        )
        .join("");
      const skillActions =
        canAttach || canMessage
          ? `<div class="actions">
              ${canAttach ? `<button type="button" class="btn secondary attach-btn" data-name="${esc(s.name)}" data-uri="${esc(s.uri)}">Attach Skill to Context</button>` : ""}
              ${canMessage ? `<button type="button" class="btn run-btn" data-name="${esc(s.name)}" data-uri="${esc(s.uri)}">Run Skill Workflow</button>` : ""}
            </div>`
          : "";
      return `<div class="card">
        <div class="row">
          <strong>${esc(s.name)}</strong>
          <span class="badge">${files.length} files</span>
        </div>
        <p class="muted">${esc(s.description)}</p>
        ${fileRows}
        ${skillActions}
      </div>`;
    })
    .join("");

  const preview = selectedContent
    ? `<div class="card">
        <div class="row">
          <strong>${esc(selectedUri)}</strong>
          ${selectedVerified !== undefined ? `<span class="badge">${selectedVerified ? "SHA-256 VERIFIED" : "UNVERIFIED"}</span>` : ""}
        </div>
        <pre>${esc(selectedContent)}</pre>
      </div>`
    : "";

  root.innerHTML = `
    <div class="card">
      <div class="row">
        <h1>Specter Skills Explorer</h1>
        <span class="badge">SEP-2640</span>
      </div>
      <p class="muted">Extension: <code>${esc(data.extension ?? "io.modelcontextprotocol/skills")}</code> · Source: <strong>${esc(data.source ?? "unknown")}</strong> · directoryRead: <strong>${String(Boolean(data.directory_read))}</strong></p>
      ${statusNote ? `<p class="muted" style="margin-top:6px">${esc(statusNote)}</p>` : ""}
    </div>
    ${cards}
    ${preview}
  `;

  root.querySelectorAll<HTMLButtonElement>(".read-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const uri = btn.dataset.uri;
      if (uri) void readSkill(uri);
    });
  });
  root.querySelectorAll<HTMLButtonElement>(".attach-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const uri = btn.dataset.uri;
      const name = btn.dataset.name;
      if (uri && name) void attachSkill(name, uri);
    });
  });
  root.querySelectorAll<HTMLButtonElement>(".run-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const uri = btn.dataset.uri;
      const name = btn.dataset.name;
      if (uri && name) void runSkill(name, uri);
    });
  });
}

async function readSkill(uri: string): Promise<void> {
  statusNote = `Loading ${uri}…`;
  render(latestPayload);
  try {
    const res = await app.callServerTool({
      name: "specter_read_skill",
      arguments: { uri },
    });
    const sc = res.structuredContent as ReadSkillResult | undefined;
    selectedUri = sc?.uri ?? uri;
    selectedContent = sc?.content ?? "";
    selectedVerified = sc?.verified;
    statusNote = sc?.verified ? `Verified SHA-256 for ${selectedUri}.` : `Loaded ${selectedUri}.`;
  } catch (err) {
    statusNote = `Failed to read ${uri}: ${String(err)}`;
  }
  render(latestPayload);
}

async function attachSkill(name: string, uri: string): Promise<void> {
  try {
    await app.updateModelContext({
      content: [
        {
          type: "resource_link",
          uri,
          name,
          title: `Skill: ${name}`,
          mimeType: "text/markdown",
        },
      ],
    });
    statusNote = `Attached skill ${name} (${uri}) to next message.`;
  } catch (err) {
    statusNote = `Unable to attach skill: ${String(err)}`;
  }
  render(latestPayload);
}

async function runSkill(name: string, uri: string): Promise<void> {
  try {
    await app.sendMessage({
      role: "user",
      content: [
        {
          type: "text",
          text: `Follow the Specter skill "${name}" (call specter_read_skill with uri="${uri}" or read ${uri}) and execute its workflow on the current repository.`,
        },
      ],
    });
    statusNote = `Sent workflow trigger for ${name}.`;
  } catch (err) {
    statusNote = `Unable to send message: ${String(err)}`;
  }
  render(latestPayload);
}

app.ontoolinput = ({ arguments: args }) => {
  root.innerHTML = `<div class="card"><h1>Loading Specter Skills…</h1><pre>${esc(JSON.stringify(args, null, 2))}</pre></div>`;
};

app.ontoolresult = (result) => {
  const sc = result.structuredContent as SkillsPayload | undefined;
  selectedUri = sc?.selected_uri ?? "";
  selectedContent = sc?.selected_content ?? "";
  selectedVerified = undefined;
  statusNote = "";
  render(sc);
};

app.ontoolcancelled = () => {
  statusNote = "Skill catalog load cancelled.";
  render(latestPayload);
};

bindHostContext(app);

void app.connect().then(() => {
  applyHostContext(app.getHostContext());
  if (latestPayload) render(latestPayload);
});
