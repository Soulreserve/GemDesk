import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type UsageSummary = {
  total_input_tokens: number;
  total_output_tokens: number;
  total_cost_usd: number;
};

type Conversation = { id: string; title: string; model: string };

function $<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) throw new Error(`Missing element #${id}`);
  return el as T;
}

const chatEl = $<HTMLElement>("chat");
const promptEl = $<HTMLTextAreaElement>("prompt");
const sendBtn = $<HTMLButtonElement>("send-btn");
const modelPicker = $<HTMLSelectElement>("model-picker");
const keyInput = $<HTMLInputElement>("api-key-input");
const saveKeyBtn = $<HTMLButtonElement>("save-key-btn");
const usageText = $<HTMLSpanElement>("usage-text");
const statusLine = $<HTMLDivElement>("status-line");
const slackToggle = $<HTMLButtonElement>("slack-toggle");
const slackPanel = $<HTMLDivElement>("slack-panel");
const slackInput = $<HTMLInputElement>("slack-webhook-input");
const saveSlackBtn = $<HTMLButtonElement>("save-slack-btn");
const slackSavedStatus = $<HTMLSpanElement>("slack-saved-status");

let activeConversationId: string | null = null;
let activeModelBubble: HTMLDivElement | null = null;
let slackConfigured = false;

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

let statusTimer: number | undefined;
function showStatus(text: string, kind: "ok" | "err") {
  statusLine.textContent = text;
  statusLine.className = kind;
  statusLine.hidden = false;
  window.clearTimeout(statusTimer);
  statusTimer = window.setTimeout(() => {
    statusLine.hidden = true;
  }, 5000);
}

function appendBubble(role: "user" | "model", text = ""): HTMLDivElement {
  const div = document.createElement("div");
  div.className = `msg ${role}`;
  div.textContent = text;
  if (role === "model") {
    const wrap = document.createElement("div");
    wrap.className = "model-wrap";
    const actions = document.createElement("div");
    actions.className = "msg-actions";
    actions.hidden = true;
    const btn = document.createElement("button");
    btn.className = "slack-send-btn";
    btn.textContent = "Send to Slack";
    btn.title = "Post this reply to #ai-handoff";
    const status = document.createElement("span");
    status.className = "slack-status";
    btn.addEventListener("click", () => sendToSlack(div, btn, status));
    actions.append(btn, status);
    wrap.append(div, actions);
    chatEl.appendChild(wrap);
  } else {
    chatEl.appendChild(div);
  }
  chatEl.scrollTop = chatEl.scrollHeight;
  return div;
}

function showSlackAction(bubble: HTMLDivElement) {
  const actions = bubble.parentElement?.querySelector<HTMLDivElement>(".msg-actions");
  if (actions && (bubble.textContent ?? "").trim()) actions.hidden = false;
}

async function sendToSlack(bubble: HTMLDivElement, btn: HTMLButtonElement, status: HTMLSpanElement) {
  const text = (bubble.textContent ?? "").trim();
  if (!text) return;
  if (!slackConfigured) {
    status.className = "slack-status err";
    status.textContent = "Save your #ai-handoff webhook first (Slack button, top right).";
    slackPanel.hidden = false;
    slackToggle.setAttribute("aria-expanded", "true");
    slackInput.focus();
    return;
  }
  btn.disabled = true;
  status.className = "slack-status";
  status.textContent = "Sending…";
  try {
    const model = modelPicker.value;
    await invoke("send_to_slack", {
      message: `*GemDesk* (${model})\n\`\`\`\n${text}\n\`\`\``,
    });
    status.className = "slack-status ok";
    status.textContent = "Sent to #ai-handoff ✓";
  } catch (err) {
    status.className = "slack-status err";
    status.textContent = `Slack error: ${errorText(err)}`;
  } finally {
    btn.disabled = false;
  }
}

function renderUsage(summary: UsageSummary) {
  usageText.textContent = `This month: ${summary.total_input_tokens.toLocaleString()} in / ${summary.total_output_tokens.toLocaleString()} out tokens • $${summary.total_cost_usd.toFixed(4)}`;
}

function renderSlackState() {
  slackToggle.classList.toggle("saved", slackConfigured);
  slackSavedStatus.textContent = slackConfigured ? "Webhook saved in OS keyring" : "No webhook saved";
  slackInput.placeholder = slackConfigured
    ? "Webhook saved in OS keyring (paste a new one to replace)"
    : "https://hooks.slack.com/services/...";
}

async function init() {
  try {
    const hasKey = await invoke<boolean>("has_api_key");
    keyInput.placeholder = hasKey ? "API key saved in OS keyring" : "Paste GEMINI_API_KEY";

    slackConfigured = await invoke<boolean>("has_slack_webhook");
    renderSlackState();

    const summary = await invoke<UsageSummary>("get_monthly_usage");
    renderUsage(summary);

    await listen<{ conversation_id: string; delta: string }>("gemini://chunk", (event) => {
      if (!activeModelBubble) activeModelBubble = appendBubble("model");
      activeModelBubble.textContent += event.payload.delta;
      chatEl.scrollTop = chatEl.scrollHeight;
    });

    await listen<{ monthly_summary: UsageSummary }>("gemini://usage", (event) => {
      renderUsage(event.payload.monthly_summary);
    });
  } catch (err) {
    showStatus(`Startup error: ${errorText(err)}`, "err");
  }
}

async function sendPrompt() {
  const text = promptEl.value.trim();
  if (!text || sendBtn.disabled) return;

  const model = modelPicker.value;
  sendBtn.disabled = true;
  let bubble: HTMLDivElement | null = null;
  let ok = false;

  try {
    if (!activeConversationId) {
      const convo = await invoke<Conversation>("create_conversation", {
        title: text.slice(0, 40),
        model,
      });
      activeConversationId = convo.id;
    }

    appendBubble("user", text);
    promptEl.value = "";
    bubble = appendBubble("model", "");
    activeModelBubble = bubble;

    const reply = await invoke<string>("send_prompt", {
      conversationId: activeConversationId,
      model,
      prompt: text,
    });
    // Fall back to the returned reply if no stream chunks were rendered.
    if (!(bubble.textContent ?? "").trim() && reply) bubble.textContent = reply;
    ok = true;
  } catch (err) {
    if (bubble) {
      bubble.textContent = `Error: ${errorText(err)}`;
      bubble.classList.add("error");
    } else {
      showStatus(`Error: ${errorText(err)}`, "err");
    }
  } finally {
    if (bubble && ok) showSlackAction(bubble);
    activeModelBubble = null;
    sendBtn.disabled = false;
    promptEl.focus();
  }
}

saveKeyBtn.addEventListener("click", async () => {
  const key = keyInput.value.trim();
  if (!key) return;
  try {
    await invoke("set_api_key", { key });
    keyInput.value = "";
    keyInput.placeholder = "API key saved in OS keyring";
    showStatus("API key saved in OS keyring.", "ok");
  } catch (err) {
    showStatus(`Could not save API key: ${errorText(err)}`, "err");
  }
});

slackToggle.addEventListener("click", () => {
  const open = slackPanel.hidden;
  slackPanel.hidden = !open;
  slackToggle.setAttribute("aria-expanded", String(open));
  if (open) slackInput.focus();
});

async function saveSlackWebhook() {
  const url = slackInput.value.trim();
  if (!url) return;
  try {
    await invoke("save_slack_webhook", { url });
    slackInput.value = "";
    slackConfigured = await invoke<boolean>("has_slack_webhook");
    renderSlackState();
    showStatus("Slack webhook saved in OS keyring.", "ok");
  } catch (err) {
    showStatus(`Could not save Slack webhook: ${errorText(err)}`, "err");
  }
}

saveSlackBtn.addEventListener("click", saveSlackWebhook);
slackInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") saveSlackWebhook();
});

sendBtn.addEventListener("click", sendPrompt);
promptEl.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    sendPrompt();
  }
});

init();
