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

async function loadHistory() {
  try {
    const data = await request("/api/history");
    const sessionTurns = data.turns.flatMap(line => line.split(/\n(?=user: |agent: )/));
    for (const line of sessionTurns) {
      if (line.startsWith("user: ")) addLine("user", line.slice(6), false, "");
      if (line.startsWith("agent: ")) addLine("agent", line.slice(7), false, "");
    }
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
    const boundary = isolated === false ? "No per-agent sandbox by default. Factory jobs use the device default or an explicitly required isolation profile." :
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

function factoryCapacity(data) {
  const tier = data.tier ? data.tier[0].toUpperCase() + data.tier.slice(1) : "Capacity unavailable";
  if (data.parallel_jobs === 0) return tier + " · New jobs paused. See Features for details.";
  return tier + " · " + (data.parallel_jobs === 1 ? "1 job at a time" : data.parallel_jobs + " parallel jobs") +
    " · " + data.queue_capacity + " total including queued";
}
function renderCapacity(hardware) {
  label("capacity-note", hardware ? [factoryCapacity(hardware), Math.round(hardware.ram_kb / 1024) + " MiB RAM",
    hardware.cpu_count + " CPUs", Math.floor(hardware.disk_free_bytes / 1048576) + " MiB free",
    hardware.container_limited && "Container limits applied",
    hardware.configuration_valid === false ? "Invalid features.json. Optional features paused." :
      "Device eligibility only. Signed policy and runtime setup still apply."].filter(Boolean).join(" · ") : "Capacity unavailable.");
  const modes = {required:"Core", auto:"Automatic", off:"Off by operator", invalid:"Invalid settings"};
  const features = [...(hardware?.features || [])].sort((a,b) => Number(a.active)-Number(b.active));
  records("features-list", features.map(f => [f.name, [modes[f.mode], f.active ? "Eligible" : f.reason || "Limited"].filter(Boolean).join(" · ")]));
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
    case "factory": return refreshFactory(force);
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
  else if (toolTab === "factory") toolTab = "files";
  if (currentTab !== "factory") closeConfirmation();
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



// The operator sees lifecycle metadata only. Runtime probes and changes are explicit.
let factoryData = null, chosenJob = "", jobFilter = "all", pendingAction = null;
let updatesPaused = false, factoryLoading = false, factoryStale = true, jobWriting = false;
let engineLoading = false;
function uiNode(tag, text, cls = "") {
  const item = document.createElement(tag);
  item.textContent = text;
  item.className = cls;
  return item;
}
function engineName(value) {
  return {docker:"Docker", openshell:"OpenShell", gvisor:"gVisor via Docker", kata:"Kata via Docker"}[value] || "Not configured";
}
function readable(value) {
  return value ? value.replaceAll("_", " ") : "Unknown";
}
function stamp(ms) {
  return ms ? new Date(ms).toISOString().slice(0,19).replace("T"," ") + " UTC" : "Unavailable";
}
function duration(ms) {
  if (!(ms >= 0)) return "—";
  if (ms < 1000) return Math.round(ms) + " ms";
  if (ms < 60000) return Math.round(ms/100)/10 + " s";
  return Math.floor(ms/60000) + "m " + Math.floor(ms/1000 % 60) + "s";
}
const activeJob = job => ["running","queued"].includes(job.status);
const executionProblem = job => ["failed","interrupted"].includes(job.status) ||
  ["pending","unknown"].includes(job.cleanup) || job.verified === false;
const needsHelp = job => executionProblem(job) || job.attention?.length > 0;
function jobIssues(job) {
  const labels = {
    check_cleanup:"Check cleanup", review_recovery:"Recovery available",
    inspect_job:job.reason ? readable(job.reason) : job.status === "interrupted" ? "Check interruption" :
      job.verified === false ? "Check verification" : "Inspect failed stage",
    export_queued:"Export queued", check_export:"Check export"
  };
  return (job.attention || []).map(code=>labels[code]).filter(Boolean).join(" · ");
}
const stateLabel = job => job.cancel_requested ? "Stopping" : readable(job.status);
const tone = job => executionProblem(job) ? "bad" : activeJob(job) ? "live" : job.status === "completed" ? "good" : "quiet";
function closeConfirmation() {
  pendingAction = null;
  get("job-confirm").hidden = true;
}
function renderJob(job) {
  if (pendingAction && (pendingAction.id !== job?.id || pendingAction.operation !== job?.operation)) closeConfirmation();
  get("job-details").hidden = !job;
  if (!job) return;
  const end = job.finished_ms || job.interrupted_ms || factoryData.observed_ms;
  const title = uiNode("div","","report-title");
  title.append(uiNode("h2",job.name),uiNode("span",stateLabel(job),"job-state "+tone(job)));
  const about = uiNode("p",[job.caller,job.tool, job.backend && engineName(job.backend)].filter(Boolean).join(" · "));
  const detail = uiNode("dl","","job-facts");
  const facts = [
    ["Submitted",stamp(job.submitted_ms)],
    ["Elapsed",duration(end-job.submitted_ms)],
    ["Queue wait",duration((job.started_ms || end)-job.submitted_ms)],
    ["Last stage",job.stage || "—"],
    job.verification ? ["Independent checks",readable(job.verification)] : ["Output check",job.verified === true ? "Matched" : job.verified === false ? "Mismatch" : "Unverified"],
    ["Cleanup",readable(job.cleanup)]
  ];
  if (job.isolation) facts.push(["Requested isolation",({managed:"Device default",container:"Container",gateway:"Gateway",gvisor:"gVisor",microvm:"MicroVM"})[job.isolation] || "Unknown"]);
  if (job.quality) {
    facts.push(["Slowest acceptance case",duration(job.quality.slowest_case_ms)]);
    if (job.quality.integration_passed) facts.push(["Integration cases passed",String(job.quality.integration_passed)]);
    if (job.quality.mutations_killed) facts.push(["Mutations detected",String(job.quality.mutations_killed)]);
  }
  if (job.build_cache) facts.push(["Build cache",readable(job.build_cache)]);
  if (job.coverage_percent != null) facts.push(["Worker line coverage",job.coverage_percent+"%"]);
  if (job.review_votes?.length) facts.push(["Reviewer votes",job.review_votes.map(v=>v?"Approve":"Reject").join(" · ")]);
  if (job.attempt) facts.push(["Attempt",job.attempt + " of " + (job.max_attempts || 2)]);
  if (job.agent_calls != null) facts.push(["Agent calls",String(job.agent_calls)]);
  if (job.estimated_cost_micros != null) facts.push(["Estimated cost","USD " + (job.estimated_cost_micros / 1e6).toFixed(6)]);
  if (job.dependency_count != null) facts.push(["Dependencies",job.dependency_count + (job.inventory_partial ? " · Partial inventory" : " · From manifests")]);
  if (job.resume_count) facts.push(["Resumed",job.resume_count + " of 2"]);
  if (job.telemetry) facts.push(["Telemetry",readable(job.telemetry)]);
  if (activeJob(job) && job.stage_started_ms) facts.push(["In stage",duration(end-job.stage_started_ms)]);
  if (job.finished_ms) facts.push(["Finished",stamp(job.finished_ms)]);
  if (job.recovered_ms) facts.push(["Recovered",stamp(job.recovered_ms)]);
  for (const [key,value] of facts) detail.append(uiNode("dt",key),uiNode("dd",value));
  const events = uiNode("ol","","job-timeline");
  for (const step of job.steps) {
    const row = uiNode("li","");
    const title = step.action === "factory.solve" && step.attempt ? "Attempt " + step.attempt : step.action;
    row.append(uiNode("code",title),uiNode("span",readable(step.status)),
      uiNode("small",Number.isFinite(step.duration_ms) ? duration(step.duration_ms) : ""));
    if (step.at_ms) row.title = stamp(step.at_ms);
    row.classList.toggle("problem",["failed","tests_failed","output_mismatch","execution_failed"].includes(step.status));
    events.append(row);
  }
  const report = [title,about];
  if (job.resumable) report.push(uiNode("p","The original caller can use factory.resume to recheck the saved change. Retrying cleanup discards it."));
  if (job.reason) report.push(uiNode("p","Failure · " + readable(job.reason),"job-error"));
  if (job.cancel_requested) report.push(uiNode("p","Stop requested. The current stage can still finish."));
  if (["pending","unknown"].includes(job.cleanup)) report.push(uiNode("p","Cleanup needs confirmation. Check the runtime before retrying cleanup.","job-error"));
  if (job.attention?.includes("export_queued")) report.push(uiNode("p",
    "Telemetry queued for retry. Check collector availability. The job result is unchanged.","job-notice"));
  if (job.attention?.includes("check_export")) report.push(uiNode("p",
    "Telemetry "+readable(job.telemetry)+". Check the collector and export settings. Keep the original job result.","job-notice"));
  report.push(detail);
  if (job.steps.length) report.push(uiNode("h3","Stage history"),events);
  else report.push(uiNode("p",activeJob(job) ? "Waiting for the first stage to finish." : "No recorded stages."));
  get("job-report").replaceChildren(...report);
  const control = get("job-action");
  control.hidden = !job.operation || !!pendingAction;
  control.disabled = factoryStale || jobWriting || updatesPaused;
  control.textContent = job.operation === "cancel" ? "Request cancellation" : "Retry cleanup";
}
function renderPrograms(rows = []) {
  const box = get("program-window");
  box.hidden = !rows.length;
  if (!rows.length) return;
  const rollbacks = rows.filter(r => r.health === "rolled_back" || r.health === "failed");
  const issues = new Set(rollbacks.map(r => r.caller + "/" + r.program));
  const count=rows.length===1 ? "1 recent operation" : rows.length+" recent operations";
  const attention=issues.size===1 ? "1 release needs attention" : issues.size+" releases need attention";
  label("program-note"," · "+count+(issues.size ? " · "+attention : ""));
  const windows = [];
  const totals = new Map();
  for (let i=0; i<rows.length; i+=8) {
    const group=rows.slice(i,i+8);
    windows.push(group.filter(r=>r.status==="completed").length+" of "+group.length);
  }
  for (const row of rows) for (const step of row.stages) {
    const category=step.stage.split("-")[0];
    totals.set(category,(totals.get(category)||0)+(step.duration_ms||0));
  }
  const slowest = [...totals].sort((a,b)=>b[1]-a[1])[0];
  label("program-trend","Completed, newest group first · "+windows.join(" / ")+
    (slowest?.[1] ? ". Most time spent on "+slowest[0]+" · "+duration(slowest[1]) : ""));
  get("program-timeline").replaceChildren(...rows.map(row=>{
    const item=uiNode("li","");
    const heading=uiNode("strong",[row.program,row.name,readable(row.status)].join(" · "));
    const rollout=row.health ? ["Current health "+readable(row.health),row.percent<100 ? "Canary "+row.percent+"%" : "Full rollout",
      row.next_probe_ms && "Next probe "+stamp(row.next_probe_ms)].filter(Boolean).join(" · ") : "";
    const meta=uiNode("small",[row.caller,stamp(row.submitted_ms),rollout].filter(Boolean).join(" · "));
    const stages=uiNode("div","");
    for (const step of row.stages) {
      const button=uiNode("button",step.stage+" · "+(step.duration_ms!=null ? duration(step.duration_ms) : readable(step.status)));
      button.type="button";
      button.title=step.job+" · "+readable(step.status);
      button.dataset.state=step.status;
      const job=factoryData?.jobs?.find(j=>j.name===step.job && j.caller===row.caller);
      button.disabled=!job;
      button.addEventListener("click",()=>{
        if (!job) return;
        jobFilter="all";
        get("job-find").value="";
        chosenJob=job.id;
        renderJobs();
        get("job-details").scrollIntoView({block:"nearest"});
      });
      stages.append(button);
    }
    item.append(heading,meta,stages);
    return item;
  }));
}
function renderDelivery(rows = [], total = rows.length) {
  const panel = get("delivery-window");
  panel.hidden = !rows.length;
  const attention = r => r.decision==="paused" || r.probe_blocked || r.schedule_blocked || r.health==="failed" ||
    r.service==="blocked" || ["blocked","repair_failed"].includes(r.incidents?.[0]?.status);
  const count = rows.filter(attention).length;
  label("delivery-note"," · "+(total>rows.length ? rows.length+" of " : "")+total+
    (total===1 ? " program" : " programs")+(count ? " · "+count+(count===1 ? " needs attention" : " need attention") : ""));
  panel.classList.toggle("needs-attention", count>0);
  const next = {
    renegotiate:"Check the new program and permissions before restarting.",
    check_budget:"Review capacity and the remaining allowance.",
    inspect_incident:"Check the failed probe and recovery result.",
    inspect_operation:"Review the latest operation and its stages.",
    check_authorization:"Check enrollment and policy.",
    check_capacity:"Check worker slots and queue depth.",
    check_cleanup:"Review pending sandbox cleanup.",
    inspect_release:"Check the active release before retrying.",
    wait_for_retry:"A retry is scheduled."
  };
  get("delivery-list").replaceChildren(...rows.map(r=>{
    const item=uiNode("li","");
    const head=uiNode("div","","delivery-head");
    const status=r.health ? readable(r.health) : "No active release";
    head.append(uiNode("strong",r.program+" · "+r.caller),
      uiNode("span",(attention(r) ? "Attention · " : "")+(r.health ? "Health "+status : status),attention(r) ? "job-error" : ""));
    item.append(head);
    const statusLine = [
      r.environment && readable(r.environment),
      r.lifecycle && r.lifecycle!=="enabled" ? "Application "+readable(r.lifecycle) :
      r.decision==="paused" ? "Stable release serving all traffic" : r.percent!=null && (r.percent===100 ? "Full rollout" : r.percent+"% canary"),
      ({sqlite:"SQLite",postgresql:"PostgreSQL",mysql:"MySQL"})[r.storage],
      r.service && "Last service status "+readable(r.service)+(r.service_observed_ms ? " at "+stamp(r.service_observed_ms) : ""),
      r.checked_ms && "Checked "+stamp(r.checked_ms)
    ].filter(Boolean);
    if (statusLine.length) item.append(uiNode("small",statusLine.join(" · ")));
    if (r.decision) item.append(uiNode("p","Traffic "+readable(r.decision)+" · "+r.samples+" sampled · "+r.failed+" failed including "+r.slow+" slow"));
    if (r.decision==="paused") item.append(uiNode("p","Sample deadline reached. Check traffic and roll back the candidate before retrying.","job-notice"));
    if (r.backup_ms) item.append(uiNode("p","Last backup activity · "+readable(r.backup_operation || "backup")+" · "+stamp(r.backup_ms)+
      (r.restore_drill==="passed" ? " · Restore drill passed" : "")));
    const timers=[r.schedule_blocked && "Maintenance paused",r.probe_blocked && "Probes paused",
      r.schedule_kind && readable(r.schedule_kind)+" · "+readable(r.schedule_status),
      r.schedule_enabled && "Maintenance enabled",r.schedule_success_ms && "Last success "+stamp(r.schedule_success_ms),
      r.blocker && readable(r.blocker)].filter(Boolean);
    if (timers.length) item.append(uiNode("p",timers.join(" · "),r.blocker ? "job-notice" : ""));
    if (r.next_action) item.append(uiNode("p",next[r.next_action] || readable(r.next_action),"job-notice"));
    if (r.budget) item.append(uiNode("p","Reserved today · "+r.budget.objectives+(r.budget.objectives===1 ? " objective · " : " objectives · ")+r.budget.calls+
      (r.budget.calls===1 ? " call · " : " calls · ")+(r.budget.unpriced_calls ? r.budget.unpriced_calls+" unpriced" :
        "USD "+(r.budget.cost_micros/1e6).toFixed(6))));
    for (const event of r.incidents || []) {
      const line = uiNode("div","","delivery-event");
      line.append(uiNode("strong",readable(event.cause)), uiNode("small",[stamp(event.detected_ms),
        readable(event.recovery),readable(event.status),event.verified_ms && "Verified "+stamp(event.verified_ms)].filter(Boolean).join(" · ")));
      item.append(line);
    }
    return item;
  }));
}
function renderAnalytics(a) {
  get("job-window").hidden = !a?.window;
  if (!a?.window) return;
  const timing = metric => metric ? duration(metric.p95_ms) : "—";
  label("job-window-note",a.terminal ? " · "+a.verified_clear+" of "+a.terminal+" finished jobs verified with clear cleanup" : " · No finished jobs");
  const stats = [
    ["Queue wait · p95",timing(a.queue)],
    ["Execution · p95",timing(a.execution)],
    ["Recovered after retry",a.recovered+" of "+a.retried],
    ["Cleanup pending",a.cleanup_pending],
    ["Check export",a.export_attention],
    ["Estimated cost",a.estimated_cost_micros == null ? "Unpriced" : "USD "+(a.estimated_cost_micros/1e6).toFixed(6)]
  ];
  get("job-measures").replaceChildren(...stats.map(([name,value])=>{
    const stat=uiNode("div","");
    stat.append(uiNode("small",name),uiNode("strong",String(value)));
    return stat;
  }));
  const failures=Object.entries(a.failure_stages).sort((a,b)=>b[1]-a[1]).map(([stage,n])=>stage+" ("+n+")");
  label("job-breakdown","Latest "+a.window+" jobs before filtering. "+
    (failures.length ? "Failures and interruptions by stage include "+failures.join(", ")+". " : "No failures or interruptions. ")+
    (a.unpriced_agent_jobs ? a.unpriced_agent_jobs+" jobs with agent calls lack a cost estimate." : ""));
}
function renderJobs() {
  if (!factoryData) return;
  const query = get("job-find").value.trim().toLowerCase();
  const jobs = factoryData.jobs.filter(job => [job.name,job.caller,job.tool,job.backend,job.isolation,job.stage,jobIssues(job)].join(" ").toLowerCase().includes(query));
  const groups = {all:jobs,active:jobs.filter(activeJob),attention:jobs.filter(needsHelp)};
  for (const button of document.querySelectorAll("[data-jobs]")) {
    button.setAttribute("aria-pressed",String(button.dataset.jobs === jobFilter));
    button.querySelector("b").textContent = groups[button.dataset.jobs].length;
  }
  const rows = groups[jobFilter];
  const selected = rows.find(job => job.id === chosenJob) || rows[0];
  chosenJob = selected?.id || "";
  get("jobs-empty").hidden = rows.length > 0;
  label("jobs-empty",factoryData.total ? "No jobs match this view." : "No jobs recorded. Ask an agent to check factory.onboard first-run before submitting a job.");
  const list = get("factory-jobs");
  const focus = list.contains(document.activeElement) && document.activeElement.dataset.job;
  const key = JSON.stringify([chosenJob,rows.map(j=>[j.id,j.status,j.stage,j.cleanup,j.cancel_requested,j.attention,j.reason,j.telemetry,j.verified])]);
  if (key !== list.renderKey) {
    list.renderKey = key;
    list.replaceChildren(...rows.map(job=>{
      const row = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.job = job.id;
      button.setAttribute("aria-pressed",String(job.id === chosenJob));
      button.append(uiNode("strong",job.name),uiNode("span",stateLabel(job),"job-state "+tone(job)),
        uiNode("small",[job.caller,job.stage,job.backend && engineName(job.backend)].filter(Boolean).join(" · ")));
      const issues = jobIssues(job);
      if (issues) button.append(uiNode("small",issues,"job-notice"));
      row.append(button);
      return row;
    }));
    if (focus) list.querySelector('[data-job="'+focus+'"]')?.focus({preventScroll:true});
  }
  renderJob(selected);
}
function updateFactoryNote() {
  if (!factoryData) return;
  label("factory-note",(updatesPaused ? "Paused" : factoryStale ? "Last read" : "Updated") + " · " +
    stamp(factoryData.observed_ms) + " · " + factoryData.jobs.length + " of " + factoryData.total + " jobs");
}
function renderEngine(data) {
  const picker = get("engine-route");
  get("route-picker").hidden = !data.can_check_routes;
  picker.disabled = engineLoading || !data.can_check_routes;
  if (!data.can_check_routes) picker.value = "";
  if (factoryData?.runtime !== data.runtime || factoryData?.can_check_routes !== data.can_check_routes) {
    label("engine-status","Connection unchecked");
    label("engine-config","Check the runtime to see its capabilities.");
  }
  label("engine-name",engineName(data.runtime));
  label("factory-budget",factoryCapacity(data) + (data.telemetry_pending ? " · " + data.telemetry_pending + " exports pending" : ""));
  get("engine-check").disabled = !data.can_check || engineLoading;
  label("engine-count",data.environments.length + " registered");
  records("engine-list",data.environments.map(e=>[e.name,[e.caller,engineName(e.backend),readable(e.phase)].join(" · ")]),
    "No registered sandboxes on this device.");
  const links=get("engine-links");
  const key=JSON.stringify(data.interfaces);
  if (links.renderKey!==key) {
    links.renderKey=key;
    links.replaceChildren(...data.interfaces.map(item=>{
      const link=uiNode("a",item.label+" ↗");
      link.href=item.url;
      link.target="_blank";
      link.rel="noopener noreferrer";
      link.title=item.origin+" · opens in a new tab";
      return link;
    }));
  }
  label("engine-help",{
    openshell:"OpenShell · Use this view for managed jobs and registrations. For the terminal dashboard, run openshell term on a configured client.",
    gvisor:"gVisor · Requires runsc on the selected Docker engine. A registration check cannot establish isolation.",
    kata:"Kata · Requires a registered runtime on a local Linux engine. A connection check cannot prove a microVM booted.",
    docker:"Docker · Check runtime verifies the local Linux engine and inspects the worker image. Keep daemon access out of worker containers."
  }[({container:"docker",gateway:"openshell",gvisor:"gvisor",microvm:"kata"})[picker.value] || data.runtime] ||
      "Set up a managed sandbox runtime in factory/runtime.json on the device.");
  label("engine-guide",data.interfaces_invalid ? "Dashboard configuration invalid. Check factory/interfaces.json." :
    "Registrations reflect device records. " + (data.interfaces.length ? "Dashboards open separately with their own sign-in." :
    "A maintainer can add dashboard links in factory/interfaces.json."));
}
async function refreshFactory(force = false) {
  if (factoryLoading || jobWriting || (!force && updatesPaused)) return;
  factoryLoading=true;
  get("factory-refresh").disabled=true;
  try {
    const data = await request("/api/factory");
    if (!unlocked) return;
    renderEngine(data);
    renderAnalytics(data.analytics);
    factoryData=data;
    renderPrograms(data.operations);
    renderDelivery(data.overview,data.program_count);
    get("metrics-export").hidden=!data.metrics?.gauges;
    factoryStale=false;
    const alert=get("factory-alert");
    alert.hidden=!data.unreadable;
    alert.textContent=data.unreadable ? data.unreadable+" unreadable records. The list may be incomplete." : "";
    renderJobs();
  } catch {
    if (!unlocked) return;
    factoryStale=true;
    closeConfirmation();
    label("factory-alert","Factory unavailable. Check the device connection and operator policy. Displayed data may be stale.");
    get("factory-alert").hidden=false;
    get("job-action").disabled=true;
    if (!factoryData) label("factory-note","No data available");
    get("jobs-empty").hidden=true;
  } finally {
    factoryLoading=false;
    if (unlocked) {
      get("factory-refresh").disabled=false;
      updateFactoryNote();
    }
  }
}
get("metrics-export").addEventListener("click",()=>{
  const snapshot=factoryData?.metrics;
  if (!snapshot?.gauges) return;
  const file=new Blob([JSON.stringify(snapshot,null,2)+"\n"],{type:"application/json"});
  const link=document.createElement("a");
  link.download="factory-metrics-"+snapshot.observed_ms+".json";
  link.href=URL.createObjectURL(file);
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),1000);
});
get("factory-pause").addEventListener("click",()=>{
  updatesPaused=!updatesPaused;
  closeConfirmation();
  get("factory-pause").setAttribute("aria-pressed",String(updatesPaused));
  label("factory-pause",updatesPaused ? "Resume updates" : "Pause updates");
  updateFactoryNote();
  renderJobs();
  if (!updatesPaused) refreshFactory(true);
});
get("factory-refresh").addEventListener("click",()=>refreshFactory(true));
get("job-find").addEventListener("input",renderJobs);
for (const button of document.querySelectorAll("[data-jobs]")) button.addEventListener("click",()=>{
  jobFilter=button.dataset.jobs;
  renderJobs();
});
get("factory-jobs").addEventListener("click",event=>{
  const button=event.target.closest("button[data-job]");
  if (!button) return;
  chosenJob=button.dataset.job;
  renderJobs();
  if (window.innerWidth<=760) get("job-details").scrollIntoView({block:"start"});
});
get("job-action").addEventListener("click",()=>{
  const job=factoryData.jobs.find(j=>j.id===chosenJob);
  if (!job?.operation || jobWriting || factoryStale || updatesPaused) return;
  pendingAction={id:job.id,operation:job.operation};
  const cancel=job.operation==="cancel";
  label("job-warning",(cancel ? "Request a stop at the next stage boundary for " : "Retry removal of the temporary sandbox for ")+
    job.name+" ("+job.caller+")? "+(!cancel && job.resumable ?
      "Cleanup permanently discards the saved change and prevents recovery." : "This does not undo completed work."));
  label("job-apply",cancel ? "Confirm cancellation" : "Confirm cleanup");
  get("job-action").hidden=true;
  get("job-confirm").hidden=false;
  get("job-back").focus();
});
get("job-back").addEventListener("click",()=>{
  closeConfirmation();
  renderJobs();
  get("job-action").focus();
});
get("job-apply").addEventListener("click",async()=>{
  if (!pendingAction || jobWriting || factoryStale || updatesPaused) return;
  jobWriting=true;
  const action=pendingAction;
  closeConfirmation();
  label("job-feedback","Waiting for confirmation…");
  try {
    const reply=await request("/api/factory/intervene",action);
    if (unlocked) label("job-feedback",readable(reply.status)+". Check the updated job.");
  } catch {
    if (unlocked) label("job-feedback","Change unconfirmed. Inspect job status before retrying.");
  } finally {
    jobWriting=false;
    if (unlocked) await refreshFactory(true);
  }
});
get("engine-route").addEventListener("change",()=>{
  label("engine-status","Connection unchecked");
  label("engine-config","Checking a route never changes the default or starts a job.");
  if (factoryData) renderEngine(factoryData);
});
get("engine-check").addEventListener("click",async()=>{
  if (!factoryData || engineLoading) return;
  const picker = get("engine-route");
  const route = picker.value;
  picker.disabled=true;
  engineLoading=true;
  get("engine-check").disabled=true;
  get("engine-inspector").open=true;
  label("engine-status","Checking…");
  label("engine-config","Checking the selected route…");
  try {
    const r=await request("/api/factory/runtime"+(route ? "?isolation="+encodeURIComponent(route) : ""));
    if (!unlocked || picker.value !== route) return;
    if (route && route !== r.isolation) throw new Error("Unexpected route");
    if (!route && factoryData.runtime !== (r.backend || null)) {
      label("engine-status","Configuration changed");
      await refreshFactory(true);
      return;
    }
    const status = r.status==="connected" ? (r.jobs_eligible===false ? "Connected · Jobs disabled" :
      "Connected · "+utcStamp(true)) : !r.backend ? "Setup required" : readable(r.status);
    label("engine-status",status);
    const hint = {
      isolation_unavailable:"No approved profile for this route. The device will refuse the job.",
      isolation_backend_mismatch:"The approved profile specifies a different backend. Check the profile before retrying.",
      invalid_runtime_config:"Check the device runtime configuration before retrying.",
      gvisor_runtime_unavailable:"Register runsc on the selected Docker engine and verify the gVisor profile.",
      kata_runtime_unavailable:"Register Kata as kata on the selected Docker engine. Check virtualization support.",
      docker_cli_missing:"Install the Docker CLI for the service account.",
      openshell_cli_missing:"Install the OpenShell CLI for the service account.",
      local_image_required:"Load the reviewed worker image on the selected engine.",
      image_lookup_failed:"Check the worker image on the selected engine.",
      image_volumes_denied:"Use a worker image without declared volumes.",
      docker_unavailable:"Check the local Docker engine and service account’s socket access.",
      gateway_unavailable:"Check the service account’s OpenShell gateway registration and connectivity."
    }[r.status];
    const flags = r.backend ? engineName(r.backend)+" · Python input "+(r.inline_python ? "enabled" : "off")+
      " · Generation "+(r.generate_python ? "enabled" : "off")+" · Model mode "+r.model_mode :
      hint ? "" : "No usable runtime profile for the default. Check factory/runtime.json on the device.";
    label("engine-config",[hint,flags,r.jobs_eligible===false && r.backend && "Check hardware limits and feature flags.",
      route && "Operator check only. The agent must check its own access with factory.onboard."].filter(Boolean).join(" "));
  } catch {
    if (unlocked) {
      label("engine-status","Check failed");
      label("engine-config","Cannot verify the configured runtime.");
    }
  } finally {
    engineLoading=false;
    if (unlocked) {
      get("engine-check").disabled=!factoryData?.can_check;
      picker.disabled=!factoryData?.can_check_routes;
    }
  }
});

bootPage();
