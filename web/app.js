const transcript = document.getElementById("transcript");
const promptBox = document.getElementById("prompt");
const sendBtn = document.getElementById("send");
const hint = document.getElementById("hint");
const mindState = document.getElementById("mind-state");
const modelName = document.getElementById("model-name");
const facts = document.getElementById("device-facts");
const guests = document.getElementById("guest-list");
const talkView = document.getElementById("talk-view");
const consoleView = document.getElementById("console-view");
const work = document.querySelector(".work");

let busy = false;
let term = null;
let termLine = "";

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

function addMessage(role, text, isError) {
  const node = document.createElement("article");
  node.className = `msg ${role}${isError ? " error" : ""}`;
  const who = document.createElement("span");
  who.className = "who";
  who.textContent = role === "user" ? "You" : "Useless";
  const body = document.createElement("div");
  if (role === "agent" && !isError) {
    body.innerHTML = renderMarkdown(text);
  } else {
    body.textContent = text;
  }
  node.append(who, body);
  transcript.append(node);
  transcript.scrollTop = transcript.scrollHeight;
}

function setBusy(next) {
  busy = next;
  sendBtn.disabled = next;
  promptBox.disabled = next;
  mindState.textContent = next ? "thinking" : "ready";
  mindState.className = `pill ${next ? "busy" : "ready"}`;
  hint.textContent = next
    ? "The mind is working. Keep this page open."
    : "The local mind answers. A turn can take a few minutes.";
}

function gb(bytes) {
  if (typeof bytes !== "number") return "—";
  return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
}

function factValue(label, value) {
  if (value == null) return "—";
  if (typeof value === "string") return value;
  if (value.error) return value.error;
  if (label === "Time") return value.utc || "—";
  if (label === "Health") {
    const memory = value.memory_available_kb
      ? `${Math.round(value.memory_available_kb / 1024)} MB free`
      : "";
    return [value.health, value.hostname, memory].filter(Boolean).join(" · ");
  }
  if (label === "Disk") return `${gb(value.filesystem_free_bytes)} free`;
  if (label === "Network") {
    return value.default_route ? `${value.hostname} · connected` : `${value.hostname} · no route`;
  }
  if (Array.isArray(value)) return value.length ? `${value.length}` : "none";
  return String(value);
}

async function refreshStatus() {
  try {
    const data = await fetch("/api/status").then((res) => res.json());
    modelName.textContent = [data.model, data.driver].filter(Boolean).join(" · ");
    if (!busy) setBusy(Boolean(data.busy));
    const rows = [
      ["Boot", data.booted ? data.booted.slice(0, 12) : "not booted"],
      ["Time", factValue("Time", data.time)],
      ["Health", factValue("Health", data.health)],
      ["Disk", factValue("Disk", data.disk)],
      ["Network", factValue("Network", data.network)],
    ];
    facts.innerHTML = rows
      .map(([label, value]) => `<div><dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd></div>`)
      .join("");
    const list = Array.isArray(data.guests) ? data.guests : data.guests?.guests || [];
    guests.innerHTML = list.length
      ? list.map((guest) => `<li>${escapeHtml(guest.name || JSON.stringify(guest))}</li>`).join("")
      : "<li>No guest agents</li>";
  } catch (err) {
    mindState.textContent = "offline";
    mindState.className = "pill";
  }
}

function writeTerm(text) {
  if (!term) return;
  term.write(String(text).replaceAll("\n", "\r\n"));
}

function writeMarkdown(text) {
  if (!term) return;
  if (typeof MarkdownRenderer === "function") {
    const md = new MarkdownRenderer({ width: term.cols || 80 });
    const rendered = md.push(`${text}\n`) + md.flush();
    term.write(rendered.replaceAll("\n", "\r\n"));
    return;
  }
  writeTerm(text);
}

function promptTerm() {
  writeTerm("\r\n> ");
}

async function sendTurn(text) {
  const line = text.trim();
  if (!line || busy) return;
  addMessage("user", line);
  writeTerm(`${line}\r\n`);
  setBusy(true);
  try {
    const res = await fetch("/api/turn", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ text: line }),
    });
    const data = await res.json();
    if (!res.ok) {
      addMessage("agent", data.error || "the mind could not answer", true);
      writeTerm(`error: ${data.error || "the mind could not answer"}\r\n`);
    } else {
      addMessage("agent", data.reply);
      writeMarkdown(data.reply);
      writeTerm("\r\n");
    }
  } catch (err) {
    addMessage("agent", "the web console lost the device", true);
    writeTerm("error: the web console lost the device\r\n");
  } finally {
    setBusy(false);
    promptTerm();
    if (work.classList.contains("console-on") && term) term.focus();
    else promptBox.focus();
    refreshStatus();
  }
}

async function setupTerm() {
  if (term) return;
  term = new WTerm(document.getElementById("terminal"), {
    cursorBlink: true,
    autoResize: true,
    onData(data) {
      if (busy) return;
      if (data === "\r") {
        const line = termLine;
        termLine = "";
        sendTurn(line);
        return;
      }
      if (data === "\u007f") {
        if (termLine.length) {
          termLine = termLine.slice(0, -1);
          term.write("\b \b");
        }
        return;
      }
      if (data >= " ") {
        termLine += data;
        term.write(data);
      }
    },
  });
  await term.init();
  term.write("Useless OS. Tell me what you want.\r\n");
  term.write("This console talks to the owning mind. It is not a shell.\r\n");
  try {
    const data = await fetch("/api/history").then((res) => res.json());
    (data.turns || []).forEach((line) => {
      term.write("\r\n");
      term.write(String(line).replaceAll("\n", "\r\n"));
      term.write("\r\n");
    });
  } catch (err) {
    // Keep the greeting if history is unavailable.
  }
  promptTerm();
  term.focus();
}

function showView(name) {
  const consoleOn = name === "console";
  document.querySelectorAll(".tab").forEach((item) => {
    const on = item.dataset.view === name;
    item.classList.toggle("is-on", on);
    item.setAttribute("aria-selected", on ? "true" : "false");
  });
  talkView.classList.toggle("is-hidden", consoleOn);
  consoleView.classList.toggle("is-hidden", !consoleOn);
  work.classList.toggle("console-on", consoleOn);
  if (consoleOn) {
    setupTerm().then(() => term && term.focus());
  } else {
    promptBox.focus();
  }
}

document.querySelectorAll(".tab").forEach((tab) => {
  tab.addEventListener("click", () => showView(tab.dataset.view));
});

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

async function loadHistory() {
  addMessage("agent", "Useless OS. Tell me what you want.");
  try {
    const data = await fetch("/api/history").then((res) => res.json());
    (data.turns || []).forEach((line) => {
      if (line.startsWith("user: ")) addMessage("user", line.slice(6));
      else if (line.startsWith("agent: ")) addMessage("agent", line.slice(7));
    });
  } catch (err) {
    // Keep the greeting if history is unavailable.
  }
}

loadHistory();
refreshStatus();
setInterval(refreshStatus, 5000);
showView("console");
