const transcript = document.getElementById("transcript");
const promptBox = document.getElementById("prompt");
const sendBtn = document.getElementById("send");
const statusLine = document.getElementById("status-line");
const statusText = document.getElementById("status-text");
const deviceState = document.getElementById("device-state");
const ownerMeta = document.getElementById("owner-meta");
const guests = document.getElementById("guest-list");
const guestCount = document.getElementById("guest-count");
const sessionList = document.getElementById("session-list");
const sessionCount = document.getElementById("session-count");
const showMore = document.getElementById("show-more");
const fileList = document.getElementById("file-list");
const fileCount = document.getElementById("file-count");
const worldList = document.getElementById("world-list");
const worldMeta = document.getElementById("world-meta");
const featuresList = document.getElementById("features-list");
const featuresMeta = document.getElementById("features-meta");
const featuresBoard = document.getElementById("features-board");
const agentsList = document.getElementById("agents-list");
const agentsMeta = document.getElementById("agents-meta");
const agentsBoard = document.getElementById("agents-board");
const callerForm = document.getElementById("caller-form");
const callerName = document.getElementById("caller-name");
const callerToken = document.getElementById("caller-token");
const viewer = document.getElementById("viewer");
const viewerTitle = document.getElementById("viewer-title");
const browseForm = document.getElementById("browse-form");
const browseUrl = document.getElementById("browse-url");
const browseFrame = document.getElementById("browse-frame");
const viewerImage = document.getElementById("viewer-image");
const viewerText = document.getElementById("viewer-text");
let viewKey = "";
let cameraLive = 0;
let browseLive = 0;
let filesPath = "";

let busy = false;
let waitStarted = 0;
let waitTimer = 0;
let sessionTurns = [];
let showAllTurns = false;
let modelLabel = "mind";
let eventSeq = 0;
let unlocked = false;
let consoleStarted = false;
let currentTab = "talk";
let toolTab = "files";
let tabSync = true;
const TABS = ["talk", "desktop", "files", "features", "agents", "device"];
let apiCredentials = "same-origin";
const nativeFetch = window.fetch.bind(window);

function apiFetch(url, init) {
  const next = Object.assign({}, init);
  if (!next.credentials) next.credentials = apiCredentials;
  return nativeFetch(url, next);
}
const banner = document.getElementById("banner");
const loginForm = document.getElementById("login");
const passphraseBox = document.getElementById("passphrase");
const loginError = document.getElementById("login-error");
const secretForm = document.getElementById("secret-form");
const secretLabel = document.getElementById("secret-label");
const secretValue = document.getElementById("secret-value");
let secretPending = "";
let secretPendingId = "";
let secretProvided = false;

function escapeHtml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function renderMarkdown(value) {
  let html = escapeHtml(value);
  html = html.replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
  html = html.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  html = html.replace(/`([^`]+)`/g, "<code>$1</code>");
  return html;
}

function utcStamp(withSeconds) {
  const now = new Date();
  const hh = String(now.getUTCHours()).padStart(2, "0");
  const mm = String(now.getUTCMinutes()).padStart(2, "0");
  const ss = String(now.getUTCSeconds()).padStart(2, "0");
  return withSeconds ? `${hh}:${mm}:${ss}` : `${hh}:${mm} UTC`;
}

function shortModel(name) {
  const raw = String(name || "mind");
  if (/qwen3-4b/i.test(raw)) return "Qwen3 4B";
  if (/stub/i.test(raw)) return "stub";
  return raw;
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
  transcript.append(wrap);
  transcript.scrollTop = transcript.scrollHeight;
}

function setStatus(kind, text) {
  statusLine.className = `status-line ${kind}`;
  statusText.textContent = text;
  const online = document.getElementById("online-state");
  deviceState.textContent = kind === "busy" ? "Device thinking" : kind === "error" ? "Device offline" : "Device online";
  ownerMeta.textContent = kind === "busy" ? "thinking" : kind === "error" ? "offline" : "ready";
  if (online) {
    online.classList.toggle("busy", kind === "busy");
    online.classList.toggle("offline", kind === "error");
  }
}

function setBusy(next) {
  busy = next;
  sendBtn.disabled = next;
  if (next) {
    if (!waitStarted) waitStarted = Date.now();
    const elapsed = Math.max(0, Math.round((Date.now() - waitStarted) / 1000));
    setStatus("busy", `thinking · ${elapsed}s · ${modelLabel}`);
    if (!waitTimer) {
      waitTimer = setInterval(() => {
        if (!busy) return;
        const seconds = Math.max(0, Math.round((Date.now() - waitStarted) / 1000));
        setStatus("busy", `thinking · ${seconds}s · ${modelLabel}`);
      }, 1000);
    }
  } else {
    waitStarted = 0;
    if (waitTimer) {
      clearInterval(waitTimer);
      waitTimer = 0;
    }
    setStatus("ready", `ready · ${modelLabel}`);
  }
}

function historyLines(turns) {
  const lines = [];
  (turns || []).forEach((turn) => {
    String(turn || "")
      .split(/\n(?=user: |agent: )/)
      .forEach((line) => {
        if (line.trim()) lines.push(line);
      });
  });
  return lines;
}

function sessionPrompts() {
  return historyLines(sessionTurns)
    .filter((line) => line.startsWith("user: "))
    .slice()
    .reverse();
}

function renderSession() {
  const prompts = sessionPrompts();
  sessionCount.textContent = String(prompts.length);
  const visible = showAllTurns ? prompts : prompts.slice(0, 6);
  sessionList.innerHTML = visible.length
    ? visible
        .map((line) => {
          const text = line.slice(6);
          return `<li><button type="button"><span class="child-name">${escapeHtml(text)}</span><span class="child-meta">turn</span></button></li>`;
        })
        .join("")
    : `<li><button type="button" disabled><span class="child-name">No turns yet</span><span class="child-meta">idle</span></button></li>`;
  showMore.hidden = prompts.length <= 6;
  showMore.textContent = showAllTurns ? "Show less" : "Show more";
}

function guestRecords(data) {
  if (Array.isArray(data)) return data;
  if (Array.isArray(data?.guests)) return data.guests;
  return [];
}

function showLogin(message) {
  unlocked = false;
  document.body.classList.add("locked");
  loginForm.hidden = false;
  if (message) {
    loginError.hidden = false;
    loginError.textContent = message;
  } else {
    loginError.hidden = true;
    loginError.textContent = "";
  }
  passphraseBox.focus();
}

function hideLogin() {
  document.body.classList.remove("locked");
  loginForm.hidden = true;
  loginError.hidden = true;
  loginError.textContent = "";
  passphraseBox.value = "";
}

async function tokenWorks() {
  try {
    const res = await apiFetch("/api/status");
    return res.ok;
  } catch (err) {
    return false;
  }
}

async function refreshPending() {
  if (!unlocked) return;
  const panel = document.getElementById("pending-panel");
  if (!panel) return;
  try {
    const res = await apiFetch("/api/pending");
    if (!res.ok) {
      panel.hidden = true;
      return;
    }
    const data = await res.json();
    if (!data.pending) {
      panel.hidden = true;
      return;
    }
    panel.hidden = false;
    document.getElementById("pending-label").textContent = data.label || "awaiting a decision";
    document.getElementById("pending-package").textContent = data.pending.package || "";
    document.getElementById("pending-version").textContent = data.pending.version || "";
    document.getElementById("pending-archive").textContent = data.pending.archive || "";
    document.getElementById("pending-status").textContent = data.pending.status || "";
    const commands = data.commands || {};
    document.getElementById("pending-commands").textContent = [commands.inspect, commands.approve, commands.reject]
      .filter(Boolean)
      .join(" · ");
  } catch (err) {
    panel.hidden = true;
  }
}

async function refreshStatus() {
  if (!unlocked) return;
  refreshPending();
  try {
    const res = await apiFetch("/api/status");
    if (res.status === 401) {
      showLogin("caller authentication is required");
      return;
    }
    const data = await res.json();
    const provider = data.provider || {};
    const reasoning = provider.reasoning || {};
    modelLabel = shortModel(provider.model || data.model) || "mind";
    const modelState = String(data.model_state || "Starting");
    const modeLabel = data.mode === "core" ? "Core" : data.mode === "remote" ? "Remote" : data.mode === "stub" || data.driver === "stub" ? "Stub" : "Local";
    const ready = reasoning.available === true || (reasoning.available == null && /ready|stub/i.test(modelState));
    const inference = `${modeLabel} / ${data.busy ? "Busy" : ready ? "Ready" : (reasoning.reason || modelState)}`;
    fillProvider(provider);
    const profile = data.bench ? "Bench" : "Development";
    const host = data.health && data.health.hostname ? data.health.hostname : "this device";
    const deviceName = document.getElementById("device-name");
    if (deviceName) deviceName.textContent = host;
    const profileFlag = document.getElementById("profile-flag");
    if (profileFlag) profileFlag.textContent = data.bench ? "BENCH" : "LIVE";
    const profileName = document.getElementById("profile-name");
    if (profileName) profileName.textContent = profile;
    const inferenceState = document.getElementById("inference-state");
    if (inferenceState) inferenceState.textContent = inference;
    const modelName = document.getElementById("model-name");
    if (modelName) modelName.textContent = modelLabel;
    const phoneMeta = document.getElementById("phone-meta");
    if (phoneMeta) phoneMeta.textContent = `${profile}  ·  ${inference}`;
    const phoneFoot = document.getElementById("phone-foot");
    if (phoneFoot) phoneFoot.textContent = `${utcStamp(false)}  ·  ${modelLabel}`;
    const talkTitle = document.getElementById("talk-title");
    if (talkTitle) talkTitle.textContent = data.bench ? "Bench investigation" : "Talk";
    deviceState.textContent = data.busy ? "Device thinking" : "Device online";
    ownerMeta.textContent = data.busy ? "thinking" : modelState.toLowerCase();
    const hint = document.getElementById("bench-hint");
    if (hint) hint.hidden = !data.bench;
    if (data.frontier_notice && data.frontier_notice !== lastFrontierNotice) {
      lastFrontierNotice = data.frontier_notice;
      addLine("status", data.frontier_notice);
    }
    if (!busy) setBusy(Boolean(data.busy));
    const list = guestRecords(data.guests);
    guestCount.textContent = String(list.length);
    guests.innerHTML = list.length
      ? list
          .map((guest) => {
            const name = guest.name || "guest";
            const state = guest.alive ? "alive" : "stopped";
            return `<li><button type="button"><span class="child-name">${escapeHtml(name)}</span><span class="child-meta">${escapeHtml(state)}</span></button></li>`;
          })
          .join("")
      : `<li><button type="button" disabled><span class="child-name">No guest agents</span><span class="child-meta">none</span></button></li>`;
  } catch (err) {
    setStatus("error", "offline");
  }
}

async function refreshSecret() {
  if (!unlocked) return;
  try {
    const res = await apiFetch("/api/secret");
    if (res.status === 401) {
      showLogin("caller authentication is required");
      return;
    }
    const data = await res.json();
    if (data.pending) {
      if (secretProvided && secretPending === data.pending) {
        secretForm.hidden = true;
        return;
      }
      secretProvided = false;
      secretPending = data.pending;
      secretPendingId = data.id || "";
      secretLabel.textContent = `The body needs the ${data.label || "secret"}. It stays with the body.`;
      secretForm.hidden = false;
      setTab("talk");
      secretValue.focus();
    } else {
      secretForm.hidden = true;
      secretPending = "";
      secretPendingId = "";
      secretProvided = false;
    }
  } catch (err) {
    /* keep the last form state */
  }
}

async function sendTurn(text) {
  const line = text.trim();
  if (!line || !unlocked) return;
  if (busy) {
    promptBox.value = text;
    return;
  }
  addLine("user", line);
  sessionTurns.push(`user: ${line}`);
  renderSession();
  setTab("talk");
  setBusy(true);
  try {
    const res = await apiFetch("/api/turn", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ text: line }),
    });
    if (res.status === 401) {
      showLogin("caller authentication is required");
      return;
    }
    const data = await res.json();
    if (!res.ok) {
      addLine("agent", data.error || "the mind could not answer", true);
    } else {
      addLine("agent", data.reply);
      sessionTurns.push(`agent: ${data.reply}`);
      renderSession();
      const beforeView = viewKey;
      await refreshView();
      await checkClaimedFiles(data.reply);
      refreshFiles();
      if (viewKey && viewKey !== beforeView) setTab("desktop");
    }
  } catch (err) {
    addLine("agent", "the web console lost the device", true);
  } finally {
    setBusy(false);
    promptBox.focus();
    refreshStatus();
  }
}

document.getElementById("composer").addEventListener("submit", (event) => {
  event.preventDefault();
  const text = promptBox.value;
  promptBox.value = "";
  growPrompt();
  sendTurn(text);
});

function growPrompt() {
  promptBox.style.height = "auto";
  promptBox.style.height = `${Math.min(promptBox.scrollHeight, 140)}px`;
}

promptBox.addEventListener("input", growPrompt);

promptBox.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    document.getElementById("composer").requestSubmit();
  }
});

document.getElementById("new-thread").addEventListener("click", () => {
  setTab("talk");
  promptBox.focus();
});

secretForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  const value = secretValue.value;
  secretValue.value = "";
  if (!value.trim()) return;
  try {
    const res = await apiFetch("/api/secret", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ value, id: secretPendingId }),
    });
    if (res.status === 401) {
      showLogin("caller authentication is required");
      return;
    }
    secretForm.hidden = true;
    secretProvided = true;
  } catch (err) {
    addLine("agent", "the body could not store that secret", true);
  }
});

let providerDirty = false;
let providerProbeHold = false;
let lastFrontierNotice = "";

function fillProvider(provider) {
  const status = document.getElementById("provider-status");
  const mode = document.getElementById("provider-mode");
  const endpoint = document.getElementById("provider-endpoint");
  const model = document.getElementById("provider-model");
  if (!providerDirty) {
    if (mode && provider.mode) mode.value = provider.mode;
    if (endpoint && document.activeElement !== endpoint) endpoint.value = provider.endpoint || "";
    if (model && document.activeElement !== model) model.value = provider.model || "";
  }
  if (status && !providerProbeHold) {
    const key = provider.key_configured ? "Key configured" : "Key not configured";
    const reason = provider.reasoning && provider.reasoning.reason ? provider.reasoning.reason : "";
    status.textContent = reason ? `${key} · ${reason}` : key;
  }
}

const providerForm = document.getElementById("provider-form");
if (providerForm) {
  providerForm.addEventListener("input", () => {
    providerDirty = true;
  });
  providerForm.addEventListener("change", () => {
    providerDirty = true;
  });
  providerForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const key = document.getElementById("provider-key");
    const mode = document.getElementById("provider-mode").value;
    const endpoint = document.getElementById("provider-endpoint").value.trim();
    const model = document.getElementById("provider-model").value.trim();
    const body = { mode };
    if (endpoint) body.endpoint = endpoint;
    if (model) body.model = model;
    try {
      const res = await apiFetch("/api/llm", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (res.status === 401) {
        showLogin("caller authentication is required");
        return;
      }
      const data = await res.json();
      if (!res.ok) {
        setStatus("error", data.error || "provider was not saved");
        return;
      }
      if (key && key.value.trim()) {
        await apiFetch("/api/secret", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ target: "frontier", value: key.value }),
        });
        key.value = "";
      }
      providerDirty = false;
      providerProbeHold = false;
      fillProvider(data);
      refreshStatus();
    } catch (err) {
      setStatus("error", "provider was not saved");
    }
  });
}
const providerProbe = document.getElementById("provider-probe");
if (providerProbe) {
  providerProbe.addEventListener("click", async () => {
    try {
      const res = await apiFetch("/api/llm/probe", { method: "POST" });
      const data = await res.json();
      const status = document.getElementById("provider-status");
      providerProbeHold = true;
      if (status) status.textContent = data.ok ? "Probe ready" : data.error || "Probe failed";
    } catch (err) {
      const status = document.getElementById("provider-status");
      providerProbeHold = true;
      if (status) status.textContent = "Probe failed";
    }
  });
}

function wideLayout() {
  return window.matchMedia("(min-width: 901px)").matches;
}

function tabFromQuery() {
  const tab = new URLSearchParams(window.location.search).get("tab") || "";
  return TABS.includes(tab) ? tab : "";
}

function syncTabQuery(tab, mode) {
  const url = new URL(window.location.href);
  if (url.searchParams.get("tab") === tab) return;
  url.searchParams.set("tab", tab);
  const next = `${url.pathname}${url.search}${url.hash}`;
  if (mode === "replace") history.replaceState({ tab }, "", next);
  else history.pushState({ tab }, "", next);
}

function setTab(next, mode) {
  const tab = TABS.includes(next) ? next : "talk";
  currentTab = tab;
  if (tab !== "talk") toolTab = tab;
  document.body.dataset.tab = tab;
  document.querySelectorAll(".tab").forEach((button) => {
    button.classList.toggle("is-on", button.getAttribute("data-tab") === tab);
  });
  const shown = tab === "talk" && wideLayout() ? toolTab : tab === "talk" ? "desktop" : tab;
  document.querySelectorAll(".panel").forEach((panel) => {
    panel.classList.toggle("is-on", panel.getAttribute("data-panel") === shown);
  });
  if (tabSync) syncTabQuery(tab, mode || "push");
  if (tab === "features") showFeatures();
  if (tab === "agents") showAgents();
  if (tab === "talk") promptBox.focus();
}

window.addEventListener("popstate", () => {
  tabSync = false;
  setTab(tabFromQuery() || "talk");
  tabSync = true;
});

document.querySelectorAll(".tab").forEach((button) => {
  button.addEventListener("click", () => {
    setTab(button.getAttribute("data-tab") || "talk");
  });
});

showMore.addEventListener("click", () => {
  showAllTurns = !showAllTurns;
  renderSession();
});

async function loadHello(ready) {
  try {
    const data = ready && ready.banner ? ready : await apiFetch("/api/hello").then((res) => res.json());
    banner.textContent = data.banner || "";
    if (data.frontier_notice) {
      lastFrontierNotice = data.frontier_notice;
      addLine("status", data.frontier_notice);
    }
    if (data.capacity_notice && String(data.capacity_notice).includes("limiting")) {
      addLine("status", data.capacity_notice);
    }
    if (Array.isArray(data.attached) && data.attached.length) {
      addLine(
        "event",
        `There is a connected device: ${data.attached.join(", ")}. Do you want me to show them?`
      );
    }
  } catch (err) {
    banner.textContent = "";
  }
}

async function pollEvents(show) {
  if (!unlocked) return;
  try {
    const data = await apiFetch(`/api/events?after=${eventSeq}`).then((res) => res.json());
    (data.events || []).forEach((event) => {
      if (show) addLine("event", event.notice);
      eventSeq = Math.max(eventSeq, event.seq || 0);
    });
  } catch (err) {
    // Keep the chat open if an event poll fails.
  }
}

async function loadHistory() {
  addLine("status", "Useless OS. Tell me what you want.");
  try {
    const data = await apiFetch("/api/history").then((res) => res.json());
    sessionTurns = data.turns || [];
    historyLines(sessionTurns).forEach((line) => {
      if (line.startsWith("user: ")) addLine("user", line.slice(6), false, "");
      else if (line.startsWith("agent: ")) addLine("agent", line.slice(7), false, "");
    });
    renderSession();
  } catch (err) {
    renderSession();
  }
}

function hideViewerParts() {
  browseFrame.hidden = true;
  viewerImage.hidden = true;
  viewerText.hidden = true;
  if (browseForm) browseForm.hidden = true;
}

async function refreshFeatures() {
  if (!unlocked) return;
  try {
    const data = await apiFetch("/api/features").then((res) => res.json());
    const features = Array.isArray(data.features) ? data.features : [];
    const active = features.filter((item) => item.active).length;
    featuresMeta.textContent = `${data.tier || "rank"} · ${active}/${features.length}`;
    featuresList.innerHTML = features
      .map((item) => {
        const state = item.active ? "on" : "off";
        return `<li><button type="button" data-board="features"><span class="child-name">${escapeHtml(item.name || "")}</span><span class="child-meta ${item.active ? "feature-on" : "feature-off"}">${state}</span></button></li>`;
      })
      .join("");
    return data;
  } catch (err) {
    featuresMeta.textContent = "rank";
    return null;
  }
}

async function showFeatures() {
  const data = await refreshFeatures();
  if (!data) return;
  const lines = [
    `tier ${data.tier}`,
    `ram ${Math.round((data.ram_kb || 0) / 1024)} MiB · cpu ${data.cpu_count}`,
    data.notice || "",
    "",
  ];
  (data.features || []).forEach((item) => {
    const state = item.active ? "on" : "off";
    const reason = item.active ? item.rank : item.reason || item.rank;
    lines.push(`${item.name}: ${state} · ${reason}`);
  });
  if (featuresBoard) featuresBoard.textContent = lines.join("\n");
}

async function refreshAgents() {
  if (!unlocked) return;
  try {
    const data = await apiFetch("/api/agents").then((res) => res.json());
    const callers = Array.isArray(data.callers) ? data.callers : [];
    agentsMeta.textContent = data.auth_required ? "auth" : "open";
    const rows = (data.doors || []).map((door) => {
      return `<li><button type="button" data-board="agents"><span class="child-name">${escapeHtml(door.name || "")}</span><span class="child-meta">${escapeHtml(door.path || "")}</span></button></li>`;
    });
    callers.forEach((name) => {
      rows.push(`<li><button type="button" data-board="agents" data-revoke="${escapeHtml(name)}"><span class="child-name">${escapeHtml(name)}</span><span class="child-meta">caller</span></button></li>`);
    });
    agentsList.innerHTML = rows.join("") || `<li><button type="button" disabled><span class="child-name">No agent doors</span><span class="child-meta">none</span></button></li>`;
    return data;
  } catch (err) {
    agentsMeta.textContent = "channel";
    return null;
  }
}

async function showAgents() {
  const data = await refreshAgents();
  if (!data) return;
  const lines = [
    `listen ${data.listen}`,
    `auth ${data.auth_required ? "required" : "open"}`,
    `card ${data.card}`,
    `stdio ${data.stdio_acp}`,
    data.advertise ? "LAN advertise on UDP 8789" : "LAN advertise off on localhost",
    "",
  ];
  (data.doors || []).forEach((door) => {
    lines.push(`${door.name} ${door.url}`);
    lines.push(`  ${door.role}`);
  });
  lines.push("");
  lines.push(data.callers && data.callers.length ? `callers: ${data.callers.join(", ")}` : "no caller tokens yet");
  if (!data.auth_enabled) {
    lines.push("Turn caller authentication on before issuing a caller token.");
  } else {
    lines.push("Issue a token below. The token is shown once.");
  }
  if (agentsBoard) agentsBoard.textContent = lines.join("\n");
  callerForm.hidden = !data.auth_enabled;
}

function showViewer() {
  setTab("desktop");
}

function stopCamera() {
  if (cameraLive) clearInterval(cameraLive);
  cameraLive = 0;
}

function stopBrowse() {
  if (browseLive) clearInterval(browseLive);
  browseLive = 0;
}

function browseSrc(url) {
  return `/api/browse?url=${encodeURIComponent(url)}`;
}

async function refreshView() {
  if (!unlocked) return;
  try {
    const view = await apiFetch("/api/view").then((res) => res.json());
    const key = JSON.stringify(view);
    if (!view.kind || key === viewKey) return;
    if (view.kind === "camera") {
      viewKey = key;
      if (!cameraLive) startCamera();
      return;
    }
    viewKey = key;
    stopCamera();
    stopBrowse();
    hideViewerParts();
    if (browseForm) browseForm.hidden = false;
    viewerTitle.textContent = view.title || view.kind;
    if (view.kind === "browse" && view.url) {
      if (document.activeElement !== browseUrl) browseUrl.value = view.url;
      startBrowse();
    } else if (view.kind === "image" && view.path) {
      viewerImage.onerror = null;
      viewerImage.hidden = false;
      viewerImage.src = `/api/media?path=${encodeURIComponent(view.path)}&t=${Date.now()}`;
    } else if (view.text) {
      viewerText.hidden = false;
      viewerText.textContent = view.text;
    }
  } catch (err) {
    // Keep the console open if the viewer cannot refresh.
  }
}

let selectedFile = "";
let lastFileList = [];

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
    rows.push(`<li><button type="button" class="${on.trim()}" data-name="${escapeHtml(path)}" data-kind="${escapeHtml(kind)}">${icon}<span class="child-name">${escapeHtml(name)}</span><span class="child-meta">${escapeHtml(meta)}</span></button></li>`);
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
  if (checked) checked.textContent = `${utcStamp(true)} UTC`;
  box.hidden = false;
}

async function previewFile(path) {
  selectedFile = path;
  fileList.innerHTML = fileButtons(lastFileList, filesPath);
  try {
    const res = await apiFetch(`/api/file?path=${encodeURIComponent(path)}`);
    const data = await res.json();
    if (!res.ok) {
      paintSource(data.error || "The body could not read that file.");
      return;
    }
    paintSource(data.text || "");
  } catch (err) {
    paintSource("The body could not read that file.");
  }
}

async function refreshFiles() {
  if (!unlocked) return;
  try {
    const query = filesPath ? `?path=${encodeURIComponent(filesPath)}` : "";
    const items = await apiFetch(`/api/files${query}`).then((res) => res.json());
    const list = Array.isArray(items) ? items : [];
    lastFileList = list;
    const files = list.filter((item) => item.kind === "file").length;
    fileCount.textContent = files === 1 ? "1 file" : `${files} files`;
    const pathLabel = document.getElementById("files-path");
    if (pathLabel) pathLabel.textContent = filesPath ? `Workspace  /  ${filesPath}` : "Workspace";
    fileList.innerHTML = fileButtons(list, filesPath);
    const selectedPresent = selectedFile && list.some((item) => (filesPath ? `${filesPath}/${item.name}` : item.name) === selectedFile && item.kind === "file");
    if (selectedPresent) {
      return;
    }
    const firstText = list.find((item) => item.kind === "file" && /\.(log|txt|md|json)$/i.test(item.name || ""));
    if (firstText) {
      previewFile(filesPath ? `${filesPath}/${firstText.name}` : firstText.name);
    }
  } catch (err) {
    fileCount.textContent = "0 files";
  }
}

function mentionedFiles(text) {
  return Array.from(String(text || "").matchAll(/\b[\w.-]+\.(?:txt|log|md|json)\b/g)).map((match) => match[0]);
}

async function checkClaimedFiles(reply) {
  const card = document.getElementById("check-card");
  if (!card) return;
  const names = mentionedFiles(reply);
  if (!names.length) {
    card.hidden = true;
    return;
  }
  let listed = lastFileList;
  try {
    const items = await apiFetch("/api/files").then((res) => res.json());
    listed = Array.isArray(items) ? items : [];
  } catch (err) {
    listed = lastFileList;
  }
  const present = new Set(listed.map((item) => item.name));
  const missing = names.find((name) => !present.has(name));
  if (!missing) {
    card.hidden = true;
    return;
  }
  card.hidden = false;
  document.getElementById("check-title").textContent = "Report missing";
  document.getElementById("check-time").textContent = utcStamp(true);
  document.getElementById("check-body").textContent = `The turn finished. The workspace check found no ${missing}.`;
}

async function openBrowse(url) {
  const target = url.trim();
  if (!target) return;
  stopCamera();
  stopBrowse();
  showViewer();
  hideViewerParts();
  if (browseForm) browseForm.hidden = false;
  viewerTitle.textContent = target;
  browseUrl.value = target;
  try {
    await apiFetch(`/api/open?url=${encodeURIComponent(target)}`);
  } catch (err) {
    // Keep the viewer open if the first capture fails.
  }
  startBrowse();
}

function startBrowse() {
  hideViewerParts();
  if (browseForm) browseForm.hidden = false;
  viewerImage.hidden = false;
  viewerImage.onerror = async () => {
    if (!browseLive && viewerImage.hidden) return;
    try {
      const view = await apiFetch("/api/view").then((res) => res.json());
      viewerImage.hidden = true;
      viewerText.hidden = false;
      viewerText.textContent = view.text || "The device could not render this page.";
    } catch (err) {
      viewerImage.hidden = true;
      viewerText.hidden = false;
      viewerText.textContent = "The device could not render this page.";
    }
  };
  const tick = () => {
    viewerImage.hidden = false;
    viewerText.hidden = true;
    viewerImage.src = `/api/browse/frame?t=${Date.now()}`;
  };
  tick();
  stopBrowse();
  browseLive = setInterval(tick, 2500);
}

function startCamera() {
  hideViewerParts();
  viewerImage.onerror = null;
  viewerTitle.textContent = "Camera";
  viewerImage.hidden = false;
  const tick = () => {
    viewerImage.src = `/api/cam/frame?t=${Date.now()}`;
  };
  tick();
  stopCamera();
  cameraLive = setInterval(tick, 2000);
}

async function showCamera() {
  showViewer();
  startCamera();
}

browseForm.addEventListener("submit", (event) => {
  event.preventDefault();
  openBrowse(browseUrl.value);
});

document.getElementById("browse-go").addEventListener("click", () => {
  showViewer();
  hideViewerParts();
  if (browseForm) browseForm.hidden = false;
  browseUrl.focus();
});

document.getElementById("camera-go").addEventListener("click", () => {
  showCamera();
});

document.getElementById("shot-go").addEventListener("click", async () => {
  try {
    const data = await apiFetch("/api/screen").then((res) => res.json());
    if (data.error) addLine("agent", data.error, true);
    else {
      await refreshView();
      setTab("desktop");
    }
  } catch (err) {
    addLine("agent", "the screen could not be captured", true);
  }
});

document.getElementById("viewer-close").addEventListener("click", () => {
  stopCamera();
  stopBrowse();
  hideViewerParts();
  if (browseForm) browseForm.hidden = false;
  viewerTitle.textContent = "Desktop";
});

featuresList.addEventListener("click", () => {
  setTab("features");
});
agentsList.addEventListener("click", async (event) => {
  const button = event.target.closest("button[data-revoke]");
  if (button) {
    const name = button.getAttribute("data-revoke");
    await apiFetch("/api/callers/revoke", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name }),
    });
    showAgents();
    return;
  }
  setTab("agents");
});
callerForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  const name = callerName.value.trim();
  if (!name) return;
  try {
    const res = await apiFetch("/api/callers", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name }),
    });
    const data = await res.json();
    if (!res.ok) {
      callerToken.hidden = false;
      callerToken.textContent = data.error || "could not issue a caller token";
      return;
    }
    callerToken.hidden = false;
    callerToken.textContent = `caller ${data.caller} token ${data.token}`;
    callerName.value = "";
    refreshAgents();
  } catch (err) {
    callerToken.hidden = false;
    callerToken.textContent = "could not issue a caller token";
  }
});

fileList.addEventListener("click", (event) => {
  const button = event.target.closest("button[data-name]");
  if (!button) return;
  const name = button.getAttribute("data-name") || "";
  const kind = button.getAttribute("data-kind");
  if (kind === "up") {
    filesPath = filesPath.split("/").slice(0, -1).join("/");
    refreshFiles();
  } else if (kind === "dir") {
    filesPath = name;
    selectedFile = "";
    const log = document.getElementById("source-log");
    if (log) log.hidden = true;
    refreshFiles();
  } else if (/\.(png|jpe?g|gif|webp)$/i.test(name)) {
    stopCamera();
    apiFetch(`/api/show?path=${encodeURIComponent(name)}`)
      .then(() => {
        viewKey = "";
        setTab("desktop");
        refreshView();
      });
  } else {
    previewFile(name);
    setTab(wideLayout() ? "files" : "files");
  }
});

document.getElementById("check-inspect")?.addEventListener("click", () => {
  setTab("files");
});

document.getElementById("tabs-more")?.addEventListener("click", () => {
  const tabs = document.querySelector(".tabs");
  if (!tabs) return;
  const max = Math.max(0, tabs.scrollWidth - tabs.clientWidth);
  tabs.scrollLeft = tabs.scrollLeft + 140 >= max - 4 ? 0 : tabs.scrollLeft + 140;
});

function tickClock() {
  const clock = document.getElementById("utc-clock");
  if (clock) clock.textContent = utcStamp(false);
  const phoneFoot = document.getElementById("phone-foot");
  if (phoneFoot) phoneFoot.textContent = `${utcStamp(false)}  ·  ${modelLabel}`;
}
tickClock();
setInterval(tickClock, 1000);

async function startConsole() {
  unlocked = true;
  hideLogin();
  if (!consoleStarted) {
    await loadHistory();
    await pollEvents(false);
    consoleStarted = true;
    setInterval(refreshStatus, 5000);
    setInterval(() => pollEvents(true), 1500);
    setInterval(refreshView, 1500);
    setInterval(refreshFiles, 4000);
    setInterval(refreshWorld, 4000);
    setInterval(refreshFeatures, 5000);
    setInterval(refreshAgents, 5000);
    setInterval(refreshSecret, 400);
  }
  refreshStatus();
  await refreshView();
  refreshFiles();
  refreshWorld();
  refreshFeatures();
  refreshAgents();
  refreshSecret();
  const requested = tabFromQuery();
  if (requested && requested !== "talk") setTab(requested, "replace");
  else setTab("talk", "replace");
  promptBox.focus();
}

async function bootPage() {
  let hello = {};
  try {
    hello = await apiFetch("/api/hello").then((res) => res.json());
  } catch (err) {
    hello = {};
  }
  if (!hello.auth_required) apiCredentials = "omit";
  await loadHello(hello);
  if (hello.auth_required && !(await tokenWorks())) {
    showLogin();
    return;
  }
  await startConsole();
}

loginForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  const passphrase = passphraseBox.value;
  try {
    const res = await apiFetch("/api/login", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ passphrase }),
    });
    const data = await res.json();
    if (!res.ok) {
      showLogin(data.error || "caller authentication failed");
      return;
    }
    await startConsole();
  } catch (err) {
    showLogin("the web console lost the device");
  }
});

async function refreshWorld() {
  if (!unlocked || !worldList || !worldMeta) return;
  try {
    const data = await apiFetch("/api/world").then((res) => res.json());
    const facts = Array.isArray(data.world) ? data.world : [];
    const reminders = Array.isArray(data.reminders) ? data.reminders : [];
    const patrol = data.patrol || {};
    worldMeta.textContent = patrol.health || "watch";
    const rows = [];
    rows.push(`<li><button type="button" class="child"><span class="child-name">patrol</span><span class="child-meta">${escapeHtml(patrol.health || "ok")}</span></button></li>`);
    facts.slice(0, 8).forEach((fact) => {
      rows.push(`<li><button type="button" class="child"><span class="child-name">${escapeHtml(fact.key || "")}</span><span class="child-meta">fact</span></button></li>`);
    });
    reminders.filter((item) => !item.fired).slice(0, 6).forEach((item) => {
      rows.push(`<li><button type="button" class="child"><span class="child-name">${escapeHtml(item.id || "")}</span><span class="child-meta">remind</span></button></li>`);
    });
    if (data.watch && data.watch.guest) {
      rows.push(`<li><button type="button" class="child"><span class="child-name">${escapeHtml(data.watch.guest)}</span><span class="child-meta">watcher</span></button></li>`);
    }
    worldList.innerHTML = rows.join("");
  } catch (err) {
    worldMeta.textContent = "watch";
  }
}

bootPage();
