"use strict";

const get = id => document.getElementById(id);
const transcript = get("transcript");
const promptBox = get("prompt");
const fileList = get("file-list");
const secretForm = get("secret-form");
const providerForm = get("provider-form");
const tabs = Array.from(document.querySelectorAll(".tab"));
let currentTab = "talk";
let toolTab = "files";
let unlocked = false;
let credentials = "same-origin";
let lastSeen = "";
let sending = false;
let deviceBusy = false;
let eventSeq = 0;
let sessionTurns = [];
let showAllTurns = false;

// The session owns all in-flight work. On authentication loss discard the
// entire protected document, including deferred responses and credentials.
const session = new AbortController();
async function request(url, body, signal = session.signal) {
  const response = await fetch(url, {
    credentials, cache: "no-store", signal,
    ...(body === undefined ? {} : {
      method: "POST", headers: {"Content-Type": "application/json"},
      body: JSON.stringify(body)
    })
  });
  if (response.status === 401 && unlocked) {
    unlocked = false;
    session.abort();
    stopViewer();
    document.body.classList.add("locked");
    document.querySelector(".shell").remove();
    location.reload();
    throw new Error("Sign in required");
  }
  const data = await response.json();
  if (!response.ok || data.error) {
    const error = new Error(data.error || "Request failed");
    error.status = response.status;
    throw error;
  }
  return data;
}

function label(id, text) {
  if (get(id).textContent !== text) get(id).textContent = text;
}

function errorText(error, fallback) {
  return error.status ? error.message : fallback;
}

function escapeHtml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function renderMarkdown(value) {
  // Process each token once. Never run formatting substitutions inside HTML attributes.
  const tokens = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|\[([^\]\n]+)\]\((https?:\/\/[^)\s]+)\)/g;
  return escapeHtml(value).replace(tokens, (_, code, strong, label, url) => {
    if (code) return "<code>" + code + "</code>";
    if (strong) return "<strong>" + strong + "</strong>";
    return '<a href="' + url + '" target="_blank" rel="noreferrer">' + label + '</a>';
  });
}

function utcStamp(withSeconds) {
  const now = new Date();
  const hh = String(now.getUTCHours()).padStart(2, "0");
  const mm = String(now.getUTCMinutes()).padStart(2, "0");
  const ss = String(now.getUTCSeconds()).padStart(2, "0");
  return withSeconds ? `${hh}:${mm}:${ss}` : `${hh}:${mm} UTC`;
}

function formatBytes(size) {
  const n = Number(size) || 0;
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(n < 10 * 1024 ? 1 : 0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function roleLabel(role) {
  if (role === "user") return "You";
  if (role === "agent") return "Resident agent";
  if (role === "event") return "Device";
  return "Status";
}

function addLine(role, text, isError, stamp) {
  const wrap = document.createElement("article");
  wrap.className = `msg ${role}${isError ? " error" : ""}`;
  const icon = document.createElement("div");
  icon.className = "msg-icon";
  icon.setAttribute("aria-hidden", "true");
  icon.innerHTML = role === "user"
    ? '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 4l6 6-6 6 M11 16h6" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg>'
    : role === "agent"
      ? '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2 5h16v12H2z M10 2v3 M6.5 10v2 M13.5 10v2" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg>'
      : '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 3v10 M10 16.2v.2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>';
  const body = document.createElement("div");
  const head = document.createElement("div");
  head.className = "msg-head";
  const label = document.createElement("span");
  label.className = "msg-role";
  label.textContent = roleLabel(role);
  const time = document.createElement("time");
  time.className = "msg-time";
  time.textContent = stamp === undefined ? utcStamp(true) : stamp;
  head.append(label, time);
  const node = document.createElement("p");
  node.className = `line ${role}${isError ? " error" : ""}`;
  if (role === "agent" && !isError) {
    node.innerHTML = renderMarkdown(text);
  } else {
    node.textContent = text;
  }
  body.append(head, node);
  wrap.append(icon, body);
  const following = transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 40;
  transcript.append(wrap);
  if (following || role === "user" || stamp === "") transcript.scrollTop = transcript.scrollHeight;
  else document.getElementById("new-messages").hidden = false;
}

function setStatus() {
  get("send").disabled = sending || deviceBusy || !unlocked;
  get("status-line").className = "status-line" + (sending || deviceBusy ? " busy" : "");
  label("status-text", sending ? "Waiting for a reply…" : deviceBusy ? "Resident agent busy" : "Operator workspace");
}

function connection(online) {
  if (online) lastSeen = utcStamp(true) + " UTC";
  get("online-state").classList.toggle("offline", !online);
  label("device-state", online ? "Device online" : lastSeen ? "Last seen " + lastSeen : "Connecting");
}

function inference(provider, state) {
  const ready = provider.reasoning?.available === true;
  switch (provider.mode) {
    case "stub": return ["Stub / Test only", "The test driver echoes prompts. Explore Features to see the device’s permitted actions."];
    case "core": return ["Core / Unavailable", "Direct actions still work. Try disk.read here. Reasoning needs a provider (inference_unavailable)."];
    case "remote": return [ready ? "Remote / Configured" : "Remote / Unavailable",
      (ready ? "" : (provider.reasoning?.reason || "Check provider settings") + ". ") +
      "Remote sends prompts and tool results to the configured endpoint."];
    case "local": return ["Local / " + (ready && state === "Ready" ? "Ready" :
      ["Starting", "Degraded", "Unavailable"].includes(state) ? state : "Unknown"),
      "Local inference uses the model installed on this device."];
    default: return ["Unknown", "Check the active provider in Device."];
  }
}

let statusRevision = 0;
async function refreshStatus() {
  const revision = ++statusRevision;
  try {
    const data = await request("/api/status");
    if (revision !== statusRevision || !unlocked) return;
    if (!data.booted) throw new Error("No active bundle");
    connection(true);
    const profile = data.profile || "Unknown";
    const provider = data.provider || {};
    const [mode, explanation] = inference(provider, data.model_state);
    const model = provider.mode === "core" ? "None" : provider.model || "Unknown";
    label("device-name", data.health?.hostname || "This device");
    get("device-name").title = get("device-name").textContent;
    label("profile-name", profile);
    label("device-profile", profile);
    label("inference-state", mode);
    label("model-name", model);
    label("mode-note", explanation);
    label("phone-meta", profile + " · " + mode);
    document.body.dataset.mode = provider.mode || "unknown";
    label("talk-title", data.bench ? "Bench investigation" : "Talk");
    get("bench-hint").hidden = !data.bench;
    deviceBusy = data.busy === true;
    setStatus();
    fillProvider(provider);
    label("evaluation", data.evaluation_enabled === true ? "Collection on · Records stay on this device until exported." :
      data.evaluation_enabled === false ? "Collection off · Use the local eval command to opt in." : "Collection status unavailable");
    const guests = Array.isArray(data.guests) ? data.guests : data.guests?.guests;
    label("guest-count", guests ? String(guests.length) : "");
    records("guest-list", (guests || []).map(g => [g.name, g.alive ? "Running" : "Stopped"]),
      guests ? "No guest agents" : "Guest list unavailable");
    tickClock();
  } catch {
    if (revision === statusRevision && unlocked) connection(false);
  }
}

function records(id, rows, empty = "") {
  const list = get(id);
  const key = JSON.stringify([rows, empty]);
  if (list.renderKey === key) return;
  list.renderKey = key;
  list.replaceChildren(...(rows.length ? rows : [[empty, ""]]).map(([name, meta]) => {
    const row = document.createElement("li");
    const value = document.createElement("span");
    value.textContent = meta;
    row.append(name || "", value);
    return row;
  }));
}

function renderSession() {
  const prompts = sessionTurns.filter(line => line.startsWith("user: ")).reverse();
  label("session-count", String(prompts.length));
  records("session-list", (showAllTurns ? prompts : prompts.slice(0, 6)).map(line => [line.slice(6), ""]), "No turns yet");
  get("show-more").hidden = prompts.length <= 6;
  label("show-more", showAllTurns ? "Show less" : "Show more");
}

get("show-more").addEventListener("click", () => {
  showAllTurns = !showAllTurns;
  renderSession();
});

async function loadHistory() {
  try {
    const data = await request("/api/history");
    sessionTurns = data.turns.flatMap(line => line.split(/\n(?=user: |agent: )/));
    for (const line of sessionTurns) {
      if (line.startsWith("user: ")) addLine("user", line.slice(6), false, "");
      if (line.startsWith("agent: ")) addLine("agent", line.slice(7), false, "");
    }
    renderSession();
  } catch {
    addLine("status", "Conversation history unavailable.", true);
  }
}

function showCheck(check) {
  const card = get("check-card");
  card.hidden = !check;
  if (!check) return;
  const outcomes = {
    missing: ["Report missing", "The workspace check found no " + check.name + "."],
    existing: ["Earlier report", check.name + " existed before this turn. Check its contents."],
    empty: ["Report unverified", check.name + " is empty."],
    found: ["Report found", check.name + " appeared in this workspace. Review the contents."],
    unavailable: ["Check unavailable", "Could not check " + check.name + " in the operator workspace."]
  };
  const [title, detail] = outcomes[check.state] || outcomes.unavailable;
  card.classList.toggle("found", check.state === "found");
  label("check-title", title);
  label("check-body", detail);
  label("check-time", utcStamp(true) + " UTC");
  get("check-inspect").dataset.path = check.state === "missing" || check.state === "unavailable" ? "" : check.name;
}

get("check-inspect").addEventListener("click", () => {
  changeDirectory("", get("check-inspect").dataset.path);
  setTab("files");
});

get("composer").addEventListener("submit", async event => {
  event.preventDefault();
  const text = promptBox.value;
  const line = text.trim();
  if (!line || sending || deviceBusy || !unlocked) return;
  sending = true;
  promptBox.value = "";
  growPrompt();
  setStatus();
  showCheck(null);
  addLine("user", line);
  promptBox.focus();
  try {
    const data = await request("/api/turn", {text: line});
    const following = transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 40;
    addLine("agent", data.reply);
    sessionTurns.push("user: " + line, "agent: " + data.reply);
    renderSession();
    showCheck(data.file_check);
    if (following) transcript.scrollTop = transcript.scrollHeight;
    if (visibleTool() === "files") refreshFiles(true);
  } catch (error) {
    if (!unlocked) return;
    addLine("status", errorText(error, "Outcome unknown. Check the workspace before repeating the request."), true);
    if (!promptBox.value) {
      promptBox.value = text;
      growPrompt();
    }
  } finally {
    sending = false;
    if (unlocked) {
      setStatus();
      refreshStatus();
    }
  }
});

function growPrompt() {
  promptBox.style.height = "auto";
  promptBox.style.height = Math.min(promptBox.scrollHeight, 140) + "px";
}

promptBox.addEventListener("input", growPrompt);
promptBox.addEventListener("keydown", event => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing && !event.repeat) {
    event.preventDefault();
    get("composer").requestSubmit();
  }
});

get("new-messages").addEventListener("click", () => {
  transcript.scrollTop = transcript.scrollHeight;
  get("new-messages").hidden = true;
  transcript.focus();
});
transcript.addEventListener("scroll", () => {
  if (transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 40) get("new-messages").hidden = true;
});


async function refreshPending() {
  const panel = get("pending-panel");
  const data = await request("/api/pending");
  panel.hidden = !data.pending;
  if (!data.pending) return;
  label("pending-label", data.label || "Decision pending");
  for (const field of ["package", "version", "archive", "status"]) {
    label("pending-" + field, data.pending[field] || "");
  }
  const {inspect, approve, reject} = data.commands || {};
  label("pending-commands", [inspect, approve, reject].filter(Boolean).join(" · "));
}

let secretId = null;
async function refreshSecret() {
  const data = await request("/api/secret");
  const id = data.pending ? data.id : null;
  if (id === secretId) return;
  secretId = id;
  get("secret-value").value = "";
  get("secret-error").hidden = true;
  secretForm.hidden = !data.pending;
  get("tab-talk").classList.toggle("attention", !!data.pending);
  if (data.pending) label("secret-label", "Enter " + (data.label || "the requested secret") + " on this device.");
}

secretForm.addEventListener("submit", async event => {
  event.preventDefault();
  const id = secretId;
  const value = get("secret-value").value;
  get("secret-value").value = "";
  if (!value.trim() || !id || get("secret-go").disabled) return;
  get("secret-go").disabled = true;
  try {
    const result = await request("/api/secret", {id, value});
    if (!result.ok) throw new Error();
    if (id === secretId) secretForm.hidden = true;
  } catch {
    if (id === secretId) {
      label("secret-error", "Storage unconfirmed. Check the request on the device.");
      get("secret-error").hidden = false;
    }
  } finally {
    get("secret-go").disabled = false;
  }
});

const modeInput = get("provider-mode");
const endpointInput = get("provider-endpoint");
const modelInput = get("provider-model");
const keyInput = get("provider-key");
let providerDirty = false;
let providerBusy = false;
let activeProvider = {};
let providerIdentity = "";

function providerControls() {
  const remote = modeInput.value === "remote";
  get("remote-fields").hidden = !remote;
  for (const field of [endpointInput, modelInput, keyInput]) field.disabled = !remote || providerBusy;
  endpointInput.required = modelInput.required = remote;
  modeInput.disabled = get("provider-save").disabled = providerBusy;
  get("provider-probe").hidden = !remote || !activeProvider.direct_actions?.includes("llm.probe");
  get("provider-probe").disabled = providerDirty || providerBusy || activeProvider.mode !== "remote";
}

function fillProvider(provider) {
  if (providerBusy) return;
  const identity = JSON.stringify([provider.mode, provider.endpoint, provider.model, provider.key_configured]);
  if (identity !== providerIdentity) label("provider-result", "");
  providerIdentity = identity;
  activeProvider = provider;
  const editable = provider.direct_actions?.includes("llm.configure");
  providerForm.hidden = !editable;
  label("provider-help", editable ? "Save settings for future turns. A blank key keeps the stored key." : "Provider settings are unavailable under this policy.");
  if (!editable) return;
  for (const option of modeInput.options) {
    option.disabled = (option.value === "remote" && !provider.remote_allowed) ||
      (option.value === "local" && provider.signed_driver !== "llama.cpp") ||
      (option.value === "stub" && provider.signed_driver !== "stub");
  }
  if (!providerDirty) {
    modeInput.value = provider.mode;
    endpointInput.value = provider.endpoint || "";
    modelInput.value = provider.remote_model || "";
  }
  const key = provider.key_configured ? "Key configured" : "No key configured";
  label("provider-status", key + (providerDirty ? " · Save before probing" : ""));
  providerControls();
}

providerForm.addEventListener("input", () => {
  providerDirty = true;
  if (modeInput.value !== "remote") keyInput.value = "";
  label("provider-result", "");
  fillProvider(activeProvider);
});

providerForm.addEventListener("submit", async event => {
  event.preventDefault();
  if (providerBusy) return;
  const body = {mode: modeInput.value};
  const key = keyInput.value.trim();
  keyInput.value = "";
  if (body.mode === "remote") {
    body.endpoint = endpointInput.value.trim();
    body.model = modelInput.value.trim();
    const url = URL.canParse(body.endpoint) && new URL(body.endpoint);
    if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) {
      label("provider-result", "Use an HTTP(S) base URL without credentials, query or fragment.");
      return;
    }
  }
  providerBusy = true;
  providerControls();
  let saved = false;
  let message;
  try {
    await request("/api/llm", body);
    saved = true;
    providerDirty = false;
    if (key && body.mode === "remote") {
      const result = await request("/api/secret", {target: "frontier", value: key});
      if (!result.ok) throw new Error();
    }
    message = key ? "Provider saved. Key stored." : "Provider saved.";
  } catch (error) {
    message = saved ? "Provider saved. Key storage " + (error.status ? "failed." : "unconfirmed.") :
      errorText(error, "Save unconfirmed. Check the device before trying again.");
  } finally {
    providerBusy = false;
    providerControls();
    await refreshStatus();
    label("provider-result", message);
  }
});

get("provider-probe").addEventListener("click", async () => {
  if (providerDirty || providerBusy) return;
  providerBusy = true;
  providerControls();
  label("provider-result", "Probing saved provider…");
  try {
    const data = await request("/api/llm/probe", {});
    if (!data.ok || data.endpoint !== activeProvider.endpoint || data.model !== activeProvider.model) throw new Error();
    label("provider-result", "Probe passed · " + data.model + " · " + utcStamp(true) + " UTC");
  } catch {
    label("provider-result", "Probe failed. Check the saved endpoint, model and key.");
  } finally {
    providerBusy = false;
    providerControls();
  }
});

// Capacity and permissions come from independent sources. Paint each when
// it arrives, and let the next read recover if either source stalls.
let featureRevision = 0;
function refreshFeatures() {
  const revision = ++featureRevision;
  const update = async (url, render) => {
    const controller = new AbortController();
    const cancel = () => controller.abort();
    const timeout = setTimeout(cancel, 6000);
    session.signal.addEventListener("abort", cancel, {once:true});
    try {
      const data = await request(url, undefined, controller.signal).catch(() => null);
      if (unlocked && revision === featureRevision) render(data);
    } finally {
      clearTimeout(timeout);
      session.signal.removeEventListener("abort", cancel);
    }
  };
  return Promise.all([update("/a2c/tools", renderTools), update("/api/features", renderCapacity)]);
}

function renderTools(data) {
  const target = data?.target;
  const capabilities = data?.capabilities;
  const list = get("capabilities");
  if (!target || !Array.isArray(capabilities)) {
    label("features-meta", "Unknown");
    label("features-board", "A2C discovery unavailable.");
    list.replaceChildren();
    list.renderKey = null;
  } else {
    label("features-meta", "Contract " + data.capability_contract);
    const scope = [target.scope, target.distribution, target.architecture, target.support].filter(Boolean).join(" · ");
    const isolated = data.isolation?.per_agent_sandbox;
    const boundary = isolated === false ? "No per-agent sandbox by default. Managed factory jobs use OpenShell." :
      isolated === true ? "Per-agent sandbox reported." : "Execution isolation unknown.";
    label("features-board", scope + "\nOperator A2C access. Named callers must discover their own tools. " + boundary);
    const key = JSON.stringify(capabilities);
    if (list.renderKey !== key) {
      list.renderKey = key;
      const states = {available: "Available", policy_denied: "Policy denied", backend_unavailable: "Backend unavailable"};
      list.replaceChildren(...capabilities.map(item => {
        const row = document.createElement("li");
        const details = document.createElement("details");
        const title = document.createElement("summary");
        const state = document.createElement("span");
        state.textContent = states[item.status] || "Unknown";
        state.className = item.status === "available" ? "feature-on" : "limited";
        title.append(item.name, state);
        const body = document.createElement("p");
        body.textContent = [item.description, item.limitation, item.actions.join(" · ")].filter(Boolean).join("\n");
        details.append(title, body);
        row.append(details);
        return row;
      }));
    }
  }
}

function renderCapacity(hardware) {
  label("capacity-note", hardware ? [hardware.tier, Math.round(hardware.ram_kb / 1024) + " MiB",
    hardware.cpu_count + " CPUs", "Capacity only. Policy still applies.", hardware.notice].filter(Boolean).join(" · ") : "Capacity unavailable.");
  records("features-list", (hardware?.features || []).map(f => [f.name, f.active ? f.rank : f.reason || "Limited"]));
}

function hideToken() {
  get("token-box").hidden = true;
  label("caller-token", "");
}
get("token-hide").addEventListener("click", hideToken);

let agentRevision = 0;
async function refreshAgents() {
  const revision = ++agentRevision;
  try {
    const data = await request("/api/agents");
    if (revision !== agentRevision) return;
    label("agents-meta", data.auth_required ? "Sign-in required" : "Local access");
    label("agents-board", "Listening on " + data.listen + "\n" +
      (data.advertise ? "LAN discovery enabled" : "LAN discovery off") + " · " + data.stdio_acp);
    records("doors", [...data.doors.map(door => [door.name + " · " + door.path, door.role]),
      ["Agent card", "/.well-known/agent-card.json"], ["Discover tools", "/a2c/tools"]]);
    const available = Array.isArray(data.callers);
    const issue = available && data.auth_enabled && data.can_issue;
    get("caller-form").hidden = !issue;
    label("caller-help", !available ? "Caller list unavailable." : !data.auth_enabled ? "Enroll locally to enable authentication." :
      issue ? "New names only. Save the token privately when it appears." : "Manage enrollment locally on the device.");
    const rows = get("agents-list");
    const key = JSON.stringify([data.callers, data.can_revoke]);
    if (rows.renderKey !== key) {
      rows.renderKey = key;
      rows.replaceChildren(...(data.callers || []).map(name => {
        const row = document.createElement("li");
        row.textContent = name;
        if (data.can_revoke) {
          const revoke = document.createElement("button");
          revoke.type = "button";
          revoke.dataset.revoke = name;
          revoke.textContent = "Revoke";
          revoke.setAttribute("aria-label", "Revoke " + name);
          row.append(revoke);
        }
        return row;
      }));
    }
    label("factory-note", !data.factory_access ? "Factory history unavailable under this policy." :
      !Array.isArray(data.factory_jobs) ? "Could not read factory history." : data.factory_jobs.length ?
      "Operator jobs only · Named agents have their own history." : "No operator jobs yet. Named agents have their own history.");
    records("factory-jobs", (data.factory_jobs || []).map(job => [job.name,
      [job.status, job.stage, "cleanup " + job.cleanup.replaceAll("_", " ")].join(" · ")]));
    label("deployment-note", !data.deployment_access ? "Deployment listing is unavailable under this policy." :
      !data.deployments ? "Could not read deployment status." : data.deployments.length ?
      "Operator view · Manage staged runtimes locally on the device." : "No local agents or services deployed.");
    records("deployments", (data.deployments || []).map(d => [d.name,
      [d.kind, d.architecture, d.state, d.pid && "PID " + d.pid].filter(Boolean).join(" · ")]));
  } catch {
    if (revision !== agentRevision) return;
    label("agents-meta", "Refresh failed");
    get("caller-form").hidden = true;
    get("agents-list").replaceChildren();
    get("agents-list").renderKey = null;
    records("factory-jobs", []);
    label("factory-note", "Factory history unavailable.");
    records("deployments", []);
    label("deployment-note", "Deployment status unavailable.");
  }
}

async function changeCaller(button, name, revoke) {
  button.disabled = true;
  hideToken();
  label("caller-status", "");
  try {
    const data = await request(revoke ? "/api/callers/revoke" : "/api/callers", {name, rotate:false});
    if (!data.ok) throw new Error();
    if (revoke) {
      label("caller-status", "Revoked " + name + ".");
    } else {
      get("caller-name").value = "";
      label("caller-status", "Token issued for " + data.caller + ". Shown once.");
      if (visibleTool() === "agents") {
        label("caller-token", data.token);
        get("token-box").hidden = false;
      }
    }
    await refreshAgents();
  } catch (error) {
    label("caller-status", errorText(error, "Change unconfirmed. Check the caller list before repeating it."));
  } finally {
    button.disabled = false;
  }
}

get("agents-list").addEventListener("click", event => {
  const button = event.target.closest("button[data-revoke]");
  if (!button) return;
  const name = button.dataset.revoke;
  if (confirm("Revoke " + name + "? Access ends immediately. Reissuing this name creates a different workspace.")) {
    changeCaller(button, name, true);
  }
});
get("caller-form").addEventListener("submit", event => {
  event.preventDefault();
  const name = get("caller-name").value.trim();
  if (name && !get("caller-issue").disabled) changeCaller(get("caller-issue"), name, false);
});


let selectedFile = "";
let filesPath = "";
let lastFileList = [];
let fileRevision = 0;
let previewRevision = 0;

function fileButtons(list, prefix) {
  const rows = [];
  if (prefix) {
    rows.push(`<li><button type="button" data-name="" data-kind="up"><svg class="file-icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M1 5l1-1h6l2 2h8l1 1v9l-1 1H2l-1-1z M2 8h16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg><span class="child-name">..</span><span class="child-meta">up</span></button></li>`);
  }
  list.forEach((item) => {
    const name = item.name || "file";
    const kind = item.kind || "file";
    const path = prefix ? `${prefix}/${name}` : name;
    const meta = kind === "file" ? formatBytes(item.size) : kind;
    const on = path === selectedFile ? " is-on" : "";
    const icon = kind === "dir"
      ? '<svg class="file-icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M1 5l1-1h6l2 2h8l1 1v9l-1 1H2l-1-1z M2 8h16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg>'
      : '<svg class="file-icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M4 2h8l4 4v12H4z M11 2v5h5 M7 11h6 M7 14h4" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg>';
    rows.push(`<li><button type="button" class="${on.trim()}" aria-pressed="${Boolean(on)}" data-name="${escapeHtml(path)}" data-kind="${escapeHtml(kind)}">${icon}<span class="child-name">${escapeHtml(name)}</span><span class="child-meta">${escapeHtml(meta)}</span></button></li>`);
  });
  return rows.length
    ? rows.join("")
    : `<li><button type="button" disabled><svg class="file-icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M4 2h8l4 4v12H4z M11 2v5h5 M7 11h6 M7 14h4" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg><span class="child-name">No files yet</span><span class="child-meta">empty</span></button></li>`;
}

function paintSource(text) {
  const box = document.getElementById("source-log");
  const lines = document.getElementById("source-lines");
  const checked = document.getElementById("source-checked");
  if (!box || !lines) return;
  const rows = String(text || "").replace(/\n$/, "").split("\n");
  lines.innerHTML = rows.map((line, index) => {
    const stamp = (line.match(/^(\d{2}:\d{2})\s+(.*)$/) || []);
    const body = stamp[2] || line;
    const tone = /abort|fail|missing/i.test(body) ? "bad" : /disconnect|full|warn/i.test(body) ? "warn" : /restored|PASS|OK/i.test(body) ? "good" : "";
    return `<li><span class="n">${index + 1}</span><span class="t">${escapeHtml(stamp[1] || "")}</span><span class="${tone}">${escapeHtml(body)}</span></li>`;
  }).join("");
  document.getElementById("preview-name").textContent = selectedFile;
  if (checked) checked.textContent = `${utcStamp(true)} UTC`;
  box.hidden = false;
}

async function previewFile(path) {
  const revision = ++previewRevision;
  selectedFile = path;
  for (const button of fileList.querySelectorAll("button[data-name]")) {
    const selected = button.dataset.name === path;
    button.classList.toggle("is-on", selected);
    button.setAttribute("aria-pressed", String(selected));
  }
  get("source-log").hidden = true;
  fileNote("Reading " + path + "…");
  try {
    const data = await request("/api/file?path=" + encodeURIComponent(path));
    if (revision !== previewRevision) return;
    fileNote("");
    paintSource(data.text);
    get("source-lines").scrollTop = 0;
  } catch (error) {
    if (revision !== previewRevision) return;
    fileNote(errorText(error, "Preview unavailable. Select the file to try again."));
  }
}

function fileNote(text) {
  label("files-note", text);
  get("files-note").hidden = !text;
}

function clearPreview() {
  ++previewRevision;
  get("source-log").hidden = true;
  get("source-lines").replaceChildren();
  selectedFile = "";
  fileNote("");
}

function changeDirectory(path, select = "") {
  filesPath = path;
  clearPreview();
  selectedFile = select;
  lastFileList = [];
  fileList.replaceChildren();
  refreshFiles(true);
}

async function refreshFiles(force = false) {
  const revision = ++fileRevision;
  const query = filesPath ? "?path=" + encodeURIComponent(filesPath) : "";
  label("files-path", "Operator workspace" + (filesPath ? " / " + filesPath : ""));
  try {
    const list = await request("/api/files" + query);
    if (revision !== fileRevision || !Array.isArray(list)) return;
    const files = list.filter(item => item.kind === "file");
    label("file-count", files.length === 1 ? "1 file" : files.length + " files");
    if (!force && fileList.childElementCount && JSON.stringify(list) === JSON.stringify(lastFileList)) return;
    const path = item => filesPath ? filesPath + "/" + item.name : item.name;
    const present = selectedFile && files.find(item => path(item) === selectedFile);
    if (!present) clearPreview();
    lastFileList = list;
    fileList.innerHTML = fileButtons(list, filesPath);
    if (present) {
      if (force) previewFile(selectedFile);
    } else {
      const first = files.find(item => /\.(log|txt|md|json)$/i.test(item.name));
      if (first) previewFile(path(first));
    }
  } catch (error) {
    if (revision !== fileRevision) return;
    clearPreview();
    label("file-count", error.status === 403 ? "Access denied" : "Unavailable");
    fileList.innerHTML = filesPath ? fileButtons([], filesPath) : "";
    lastFileList = null;
    fileNote(errorText(error, "Could not refresh the workspace."));
  }
}

get("preview-refresh").addEventListener("click", () => previewFile(selectedFile));
fileList.addEventListener("click", async event => {
  const button = event.target.closest("button[data-name]");
  if (!button) return;
  const {name, kind} = button.dataset;
  if (kind === "up") changeDirectory(filesPath.split("/").slice(0,-1).join("/"));
  else if (kind === "dir") changeDirectory(name);
  else if (/\.(png|jpe?g|gif|webp)$/i.test(name)) {
    try {
      await request("/api/show?path=" + encodeURIComponent(name));
      setTab("desktop");
      loadView();
    } catch (error) {
      fileNote(errorText(error, "Could not open the image."));
    }
  } else previewFile(name);
});


const image = get("viewer-image");
let streamTimer = 0;
let viewerRevision = 0;
let viewKey = "";

function stopViewer(message = "Viewer stopped.") {
  viewerRevision++;
  clearTimeout(streamTimer);
  image.onload = image.onerror = null;
  image.removeAttribute("src");
  image.hidden = true;
  label("viewer-title", "Desktop");
  label("viewer-text", message);
  get("viewer-text").hidden = false;
  get("browse-form").hidden = false;
}

function showImage(title, url, interval, fallback) {
  stopViewer("Loading…");
  const revision = viewerRevision;
  label("viewer-title", title);
  get("browse-form").hidden = title === "Camera";
  function tick() {
    if (revision === viewerRevision) image.src = url + Date.now();
  }
  image.onerror = () => {
    if (revision === viewerRevision) stopViewer(fallback || title + " unavailable. Check access and device support.");
  };
  image.onload = () => {
    if (revision !== viewerRevision) return;
    get("viewer-text").hidden = true;
    image.hidden = false;
    if (interval) streamTimer = setTimeout(tick, interval);
  };
  tick();
}

async function loadView(force = true) {
  const revision = viewerRevision;
  try {
    const view = await request("/api/view");
    if (revision !== viewerRevision || !view.kind) return;
    const key = JSON.stringify(view);
    if (!force && key === viewKey) return;
    viewKey = key;
    if (view.kind === "camera") {
      stopViewer("Select Camera to start a live view.");
    } else if (view.kind === "browse" && view.url) {
      get("browse-url").value = view.url;
      showImage(view.title || view.url, "/api/browse/frame?t=", 2500, view.text);
    } else if (view.kind === "image" && view.path) {
      showImage(view.title || view.path, "/api/media?path=" + encodeURIComponent(view.path) + "&t=");
    } else if (view.text) stopViewer(view.text);
  } catch {
    if (force && revision === viewerRevision) stopViewer("Device view unavailable.");
  }
}

get("browse-form").addEventListener("submit", async event => {
  event.preventDefault();
  const url = get("browse-url").value.trim();
  if (!url) return;
  stopViewer("Opening page on this device…");
  const revision = viewerRevision;
  try {
    await request("/api/open?url=" + encodeURIComponent(url));
    if (revision === viewerRevision) await loadView();
  } catch (error) {
    if (revision === viewerRevision) stopViewer(errorText(error, "Page unavailable."));
  }
});
get("browse-go").addEventListener("click", () => {
  stopViewer("Enter a URL to open on the device.");
  get("browse-url").focus();
});
get("camera-go").addEventListener("click", () => showImage("Camera", "/api/cam/frame?t=", 2000));
get("shot-go").addEventListener("click", async () => {
  stopViewer("Capturing the device screen…");
  const revision = viewerRevision;
  try {
    await request("/api/screen");
    if (revision === viewerRevision) await loadView();
  } catch (error) {
    if (revision === viewerRevision) stopViewer(errorText(error, "Screen capture unavailable."));
  }
});
get("viewer-close").addEventListener("click", () => stopViewer());

async function refreshWorld() {
  try {
    const data = await request("/api/world");
    label("world-meta", data.patrol?.health || "Unknown");
    records("world-list", [
      ...data.devices.map(name => [name, "Attached"]),
      ...data.world.slice(0,8).map(fact => [fact.key, "Fact"]),
      ...data.reminders.filter(item => !item.fired).slice(0,6).map(item => [item.id, "Reminder"]),
      ...(data.watch?.guest ? [[data.watch.guest, "Watcher"]] : [])
    ], "No devices, facts or reminders");
  } catch {
    label("world-meta", "Unavailable");
  }
}

const desktop = window.matchMedia("(min-width: 901px)");
function wideLayout() {
  return desktop.matches;
}
function visibleTool() {
  if (currentTab !== "talk") return currentTab;
  return wideLayout() ? toolTab : "";
}

function refreshTool(force = false) {
  switch (visibleTool()) {
    case "features": return refreshFeatures();
    case "agents": return refreshAgents();
    case "files": return refreshFiles(force);
    case "device": return refreshWorld();
    case "desktop": if (force) return loadView(false);
  }
}
function tabFromQuery() {
  return new URLSearchParams(location.search).get("tab");
}
function setTab(next, mode = "push") {
  const oldTool = visibleTool();
  const active = tabs.find(button => button.getAttribute("data-tab") === next) || tabs[0];
  currentTab = active.dataset.tab;
  if (currentTab !== "talk") toolTab = currentTab;
  const shown = visibleTool();
  if (shown !== "agents") hideToken();
  if (oldTool === "desktop" && shown !== "desktop") stopViewer();
  document.body.dataset.tab = currentTab;
  for (const tab of tabs) {
    tab.classList.toggle("is-on", tab === active);
    tab.setAttribute("aria-pressed", String(tab === active));
  }
  for (const panel of document.querySelectorAll(".panel")) {
    panel.classList.toggle("is-on", panel.dataset.panel === shown);
  }
  if (!wideLayout()) active.scrollIntoView({block:"nearest", inline:"nearest"});
  if (mode && tabFromQuery() !== currentTab) {
    const url = new URL(location.href);
    url.searchParams.set("tab", currentTab);
    if (mode === "push") history.pushState(null, "", url);
    else history.replaceState(null, "", url);
  }
  if (currentTab === "talk") {
    growPrompt();
    if (!wideLayout() && get("new-messages").hidden) transcript.scrollTop = transcript.scrollHeight;
  }
  if (shown && (shown !== oldTool || mode === "replace" || mode === null)) refreshTool(true);
}
for (const button of tabs) button.addEventListener("click", () => setTab(button.dataset.tab));
window.addEventListener("popstate", () => setTab(tabFromQuery(), null));
desktop.addEventListener("change", () => setTab(currentTab, null));
function sizeNav() {
  const nav = document.querySelector(".tabs");
  get("tabs-more").hidden = nav.scrollWidth <= nav.clientWidth + (get("tabs-more").hidden ? 0 : 44);
}
window.addEventListener("resize", sizeNav);
get("tabs-more").addEventListener("click", () => {
  const nav = document.querySelector(".tabs");
  nav.scrollLeft = nav.scrollLeft >= nav.scrollWidth - nav.clientWidth - 2 ? 0 : nav.scrollLeft + 140;
});
get("new-thread").addEventListener("click", () => {
  setTab("talk");
  promptBox.focus();
});

function tickClock() {
  label("utc-clock", utcStamp(false));
  label("phone-foot", utcStamp(false) + " · " + get("model-name").textContent);
}

async function pollEvents(show) {
  const data = await request("/api/events?after=" + eventSeq);
  for (const event of data.events || []) {
    if (show) addLine("event", event.notice);
    eventSeq = Math.max(eventSeq, event.seq || 0);
  }
}

// Avoid accumulating requests on a slow device. A failed read never repeats a write.
async function poll(read, delay) {
  if (!unlocked) return;
  try {
    if (!document.hidden) await read();
  } catch {
    // Transient notification failures are retried on the next poll.
  }
  if (unlocked) setTimeout(() => poll(read, delay), delay);
}

function showLogin(message) {
  get("connecting").hidden = true;
  get("login").hidden = false;
  get("login-error").hidden = !message;
  label("login-error", message || "");
  get("passphrase").focus();
}

async function startConsole(hello) {
  unlocked = true;
  get("login").hidden = true;
  get("connecting").hidden = true;
  document.body.classList.remove("locked");
  sizeNav();
  if (hello.attached?.length) addLine("event", "Connected devices · " + hello.attached.join(", "));
  if (hello.capacity_notice?.includes("limiting")) addLine("status", hello.capacity_notice);
  setTab(tabFromQuery(), "replace");
  await Promise.all([loadHistory(), refreshStatus(), pollEvents(false).catch(() => {})]);
  if (!unlocked) return;
  setInterval(tickClock, 1000);
  setTimeout(() => poll(refreshStatus, 5000), 5000);
  setTimeout(() => poll(refreshTool, 8000), 8000);
  poll(() => pollEvents(true), 2000);
  poll(refreshPending, 5000);
  poll(refreshSecret, 1000);
}

async function bootPage() {
  try {
    const hello = await request("/api/hello");
    credentials = hello.auth_required ? "same-origin" : "omit";
    if (hello.auth_required) {
      try {
        await request("/api/status");
      } catch (error) {
        if (error.status === 401) return showLogin();
        throw error;
      }
    }
    await startConsole(hello);
  } catch {
    label("connecting", "Cannot reach the device. Retrying…");
    setTimeout(bootPage, 5000);
  }
}

get("login").addEventListener("submit", async event => {
  event.preventDefault();
  const passphrase = get("passphrase").value;
  get("passphrase").value = "";
  get("login-go").disabled = true;
  try {
    await request("/api/login", {passphrase});
    await bootPage();
  } catch (error) {
    showLogin(errorText(error, "Cannot reach the device."));
  } finally {
    get("login-go").disabled = false;
  }
});

bootPage();
