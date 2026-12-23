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
const viewer = document.getElementById("viewer");
const viewerTitle = document.getElementById("viewer-title");
const browseForm = document.getElementById("browse-form");
const browseUrl = document.getElementById("browse-url");
const browseFrame = document.getElementById("browse-frame");
const viewerImage = document.getElementById("viewer-image");
const viewerText = document.getElementById("viewer-text");
let viewKey = "";
let cameraLive = 0;
let filesPath = "";

let busy = false;
let sessionTurns = [];
let showAllTurns = false;
let modelLabel = "mind";
let eventSeq = 0;
let unlocked = false;
let consoleStarted = false;
const banner = document.getElementById("banner");
const loginForm = document.getElementById("login");
const passphraseBox = document.getElementById("passphrase");
const loginError = document.getElementById("login-error");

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

function addLine(role, text, isError) {
  const node = document.createElement("p");
  node.className = `line ${role}${isError ? " error" : ""}`;
  if (role === "agent" && !isError) {
    node.innerHTML = renderMarkdown(text);
  } else {
    node.textContent = text;
  }
  transcript.append(node);
  transcript.scrollTop = transcript.scrollHeight;
}

function setStatus(kind, text) {
  statusLine.className = `status-line ${kind}`;
  statusText.textContent = text;
  deviceState.textContent = kind === "busy" ? "thinking" : kind === "error" ? "offline" : "ready";
  ownerMeta.textContent = deviceState.textContent;
}

function setBusy(next) {
  busy = next;
  sendBtn.disabled = next;
  promptBox.disabled = next;
  if (next) setStatus("busy", `thinking · ${modelLabel}`);
  else setStatus("ready", `ready · ${modelLabel}`);
}

function sessionPrompts() {
  return sessionTurns.filter((line) => line.startsWith("user: ")).slice().reverse();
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
    const res = await fetch("/api/status");
    return res.ok;
  } catch (err) {
    return false;
  }
}

async function refreshStatus() {
  if (!unlocked) return;
  try {
    const res = await fetch("/api/status");
    if (res.status === 401) {
      showLogin("caller authentication is required");
      return;
    }
    const data = await res.json();
    modelLabel = [data.model, data.driver].filter(Boolean).join(" · ") || "mind";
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

async function sendTurn(text) {
  const line = text.trim();
  if (!line || busy || !unlocked) return;
  addLine("user", line);
  sessionTurns.push(`user: ${line}`);
  renderSession();
  setBusy(true);
  try {
    const res = await fetch("/api/turn", {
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
      refreshView();
      refreshFiles();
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
  sendTurn(text);
});

promptBox.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    document.getElementById("composer").requestSubmit();
  }
});

document.getElementById("new-thread").addEventListener("click", () => {
  promptBox.focus();
});

showMore.addEventListener("click", () => {
  showAllTurns = !showAllTurns;
  renderSession();
});

async function loadHello(ready) {
  try {
    const data = ready && ready.banner ? ready : await fetch("/api/hello").then((res) => res.json());
    banner.textContent = data.banner || "";
    if (data.frontier_notice) addLine("status", data.frontier_notice);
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
    const data = await fetch(`/api/events?after=${eventSeq}`).then((res) => res.json());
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
    const data = await fetch("/api/history").then((res) => res.json());
    sessionTurns = data.turns || [];
    sessionTurns.forEach((line) => {
      if (line.startsWith("user: ")) addLine("user", line.slice(6));
      else if (line.startsWith("agent: ")) addLine("agent", line.slice(7));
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
}

function showViewer() {
  viewer.hidden = false;
}

function stopCamera() {
  if (cameraLive) clearInterval(cameraLive);
  cameraLive = 0;
}

function browseSrc(url) {
  return `/api/browse?url=${encodeURIComponent(url)}`;
}

async function refreshView() {
  if (!unlocked) return;
  try {
    const view = await fetch("/api/view").then((res) => res.json());
    const key = JSON.stringify(view);
    if (!view.kind || key === viewKey) return;
    if (view.kind === "camera") {
      viewKey = key;
      if (!cameraLive) showCamera();
      return;
    }
    viewKey = key;
    stopCamera();
    showViewer();
    hideViewerParts();
    viewerTitle.textContent = view.title || view.kind;
    if (view.kind === "browse" && view.url) {
      if (document.activeElement !== browseUrl) browseUrl.value = view.url;
      browseFrame.hidden = false;
      const next = browseSrc(view.url);
      if (!browseFrame.src.endsWith(next)) browseFrame.src = next;
    } else if (view.kind === "image" && view.path) {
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

function fileButtons(list, prefix) {
  const rows = [];
  if (prefix) {
    rows.push(`<li><button type="button" data-name="" data-kind="up"><span class="child-name">..</span><span class="child-meta">up</span></button></li>`);
  }
  list.forEach((item) => {
    const name = item.name || "file";
    const kind = item.kind || "file";
    const path = prefix ? `${prefix}/${name}` : name;
    rows.push(`<li><button type="button" data-name="${escapeHtml(path)}" data-kind="${escapeHtml(kind)}"><span class="child-name">${escapeHtml(name)}</span><span class="child-meta">${escapeHtml(kind)}</span></button></li>`);
  });
  return rows.length
    ? rows.join("")
    : `<li><button type="button" disabled><span class="child-name">No files yet</span><span class="child-meta">empty</span></button></li>`;
}

async function refreshFiles() {
  if (!unlocked) return;
  try {
    const query = filesPath ? `?path=${encodeURIComponent(filesPath)}` : "";
    const items = await fetch(`/api/files${query}`).then((res) => res.json());
    const list = Array.isArray(items) ? items : [];
    fileCount.textContent = String(list.length);
    fileList.innerHTML = fileButtons(list, filesPath);
  } catch (err) {
    fileCount.textContent = "0";
  }
}

async function openBrowse(url) {
  const target = url.trim();
  if (!target) return;
  stopCamera();
  showViewer();
  hideViewerParts();
  viewerTitle.textContent = target;
  browseUrl.value = target;
  browseFrame.hidden = false;
  browseFrame.src = browseSrc(target);
  try {
    await fetch(`/api/open?url=${encodeURIComponent(target)}`);
  } catch (err) {
    // The viewer still shows the page if the OS browser cannot open.
  }
}

async function showCamera() {
  showViewer();
  hideViewerParts();
  viewerTitle.textContent = "Camera";
  viewerImage.hidden = false;
  const tick = () => {
    viewerImage.src = `/api/cam/frame?t=${Date.now()}`;
  };
  tick();
  stopCamera();
  cameraLive = setInterval(tick, 2000);
}

browseForm.addEventListener("submit", (event) => {
  event.preventDefault();
  openBrowse(browseUrl.value);
});

document.getElementById("browse-go").addEventListener("click", () => {
  showViewer();
  browseUrl.focus();
});

document.getElementById("camera-go").addEventListener("click", () => {
  showCamera();
});

document.getElementById("shot-go").addEventListener("click", async () => {
  try {
    const data = await fetch("/api/screen").then((res) => res.json());
    if (data.error) addLine("agent", data.error, true);
    else refreshView();
  } catch (err) {
    addLine("agent", "the screen could not be captured", true);
  }
});

document.getElementById("viewer-close").addEventListener("click", () => {
  stopCamera();
  hideViewerParts();
  viewerTitle.textContent = "Desktop";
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
    refreshFiles();
  } else if (/\.(png|jpe?g|gif|webp)$/i.test(name)) {
    stopCamera();
    fetch(`/api/show?path=${encodeURIComponent(name)}`)
      .then(() => {
        viewKey = "";
        refreshView();
      });
  } else {
    sendTurn(`read file ${name}`);
  }
});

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
  }
  refreshStatus();
  refreshView();
  refreshFiles();
  refreshWorld();
  promptBox.focus();
}

async function bootPage() {
  let hello = {};
  try {
    hello = await fetch("/api/hello").then((res) => res.json());
  } catch (err) {
    hello = {};
  }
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
    const res = await fetch("/api/login", {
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
    const data = await fetch("/api/world").then((res) => res.json());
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
