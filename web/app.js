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

let busy = false;
let sessionTurns = [];
let showAllTurns = false;
let modelLabel = "mind";
let eventSeq = 0;
const banner = document.getElementById("banner");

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

async function refreshStatus() {
  try {
    const data = await fetch("/api/status").then((res) => res.json());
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
  if (!line || busy) return;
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
    const data = await res.json();
    if (!res.ok) {
      addLine("agent", data.error || "the mind could not answer", true);
    } else {
      addLine("agent", data.reply);
      sessionTurns.push(`agent: ${data.reply}`);
      renderSession();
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

async function loadHello() {
  try {
    const data = await fetch("/api/hello").then((res) => res.json());
    banner.textContent = data.banner || "";
    if (data.frontier_notice) addLine("status", data.frontier_notice);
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

async function pollEvents() {
  try {
    const data = await fetch(`/api/events?after=${eventSeq}`).then((res) => res.json());
    (data.events || []).forEach((event) => {
      addLine("event", event.notice);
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

loadHello();
loadHistory();
refreshStatus();
pollEvents();
setInterval(refreshStatus, 5000);
setInterval(pollEvents, 1500);
promptBox.focus();
