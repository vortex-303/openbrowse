const HOST_NAME = "com.openbrowse.browser";
const RECONNECT_MS = 1500;

const RECONNECT_ALARM = "openbrowse-browser-reconnect";
let port = null;
let reconnectTimer = null;
let hello = null;
let hostReady = false;
let lastError = "";

function browserName() {
  const ua = navigator.userAgent;
  if (ua.includes("Edg/")) return "Microsoft Edge";
  if (ua.includes("OPR/")) return "Opera";
  if (ua.includes("Chrome/")) return "Google Chrome";
  if (ua.includes("Chromium/")) return "Chromium";
  return "Chrome-compatible";
}

function status() {
  return {
    connected: Boolean(port && hello && hostReady),
    browser: hello?.browser ?? browserName(),
    version: hello?.version ?? "0.2.0",
    error: lastError,
  };
}

async function rememberStatus() {
  await chrome.storage.local.set({ openbrowseStatus: status() });
}

function connectNative() {
  if (port) return;
  try {
    lastError = "";
    hostReady = false;
    port = chrome.runtime.connectNative(HOST_NAME);
  } catch (error) {
    lastError = String(error?.message ?? error);
    port = null;
    rememberStatus();
    scheduleReconnect();
    return;
  }
  port.onMessage.addListener((message) => {
    if (message?.type === "ready") {
      hostReady = true;
      rememberStatus();
      return;
    }
    if (message?.type === "tool_request") {
      handleTool(message).catch((error) => {
        port?.postMessage({
          type: "tool_response",
          requestId: message.requestId,
          error: String(error?.message ?? error),
        });
      });
    }
  });
  port.onDisconnect.addListener(() => {
    lastError =
      chrome.runtime.lastError?.message ??
      "native host disconnected; run scripts/install-browser-host.sh and reload the extension";
    port = null;
    hello = null;
    hostReady = false;
    rememberStatus();
    scheduleReconnect();
  });
  hello = { type: "hello", browser: browserName(), version: "0.2.0" };
  try {
    port.postMessage(hello);
  } catch (error) {
    lastError = String(error?.message ?? error);
    hello = null;
    hostReady = false;
  }
  rememberStatus();
}

function scheduleReconnect() {
  chrome.alarms.create(RECONNECT_ALARM, { periodInMinutes: 0.5 });
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    connectNative();
  }, RECONNECT_MS);
}

async function selectedTab() {
  const { selectedTabId } = await chrome.storage.local.get(["selectedTabId"]);
  if (selectedTabId) {
    try {
      return await chrome.tabs.get(selectedTabId);
    } catch {}
  }
  const [active] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (active) {
    await chrome.storage.local.set({ selectedTabId: active.id });
    return active;
  }
  const tabs = await chrome.tabs.query({});
  return tabs[0] ?? null;
}

async function selectTab(tab) {
  if (!tab?.id) throw new Error("tab has no id");
  await chrome.storage.local.set({ selectedTabId: tab.id });
  await chrome.tabs.update(tab.id, { active: true });
  if (tab.windowId !== undefined) {
    await chrome.windows.update(tab.windowId, { focused: true });
  }
}

async function ensureTab() {
  const tab = await selectedTab();
  if (tab) return tab;
  const created = await chrome.tabs.create({ url: "about:blank", active: true });
  await selectTab(created);
  return created;
}

async function waitComplete(tabId, timeoutMs = 10000) {
  const current = await chrome.tabs.get(tabId);
  if (current.status === "complete") return current;
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      chrome.tabs.onUpdated.removeListener(listener);
      chrome.tabs.get(tabId).then(resolve).catch(() => resolve(current));
    }, timeoutMs);
    const listener = (id, info, tab) => {
      if (id === tabId && info.status === "complete") {
        clearTimeout(timer);
        chrome.tabs.onUpdated.removeListener(listener);
        resolve(tab);
      }
    };
    chrome.tabs.onUpdated.addListener(listener);
  });
}

// ---- Chrome DevTools Protocol bridge (chrome.debugger) ----
// OpenBrowse writes every page tool once on top of CDP (src/browser_tools.rs). This extension only
// attaches the debugger to the selected tab, forwards commands, and buffers the tab's events. Attach is lazy and
// the debugger detaches after IDLE_DETACH_MS without use, so Chrome's "started debugging this browser" bar only
// shows while OpenBrowse is working with the tab.
const MAX_EVENTS = 500;
const IDLE_DETACH_MS = 10 * 60 * 1000;
const IDLE_ALARM = "openbrowse-debugger-idle";
const attached = new Map(); // tabId -> { events: [], lastUsed }
const DOMAINS = ["Page.enable", "Runtime.enable", "Network.enable", "Log.enable"];

chrome.debugger.onEvent.addListener((source, method, params) => {
  const state = attached.get(source.tabId);
  if (!state) return;
  state.events.push({ method, params });
  if (state.events.length > MAX_EVENTS) state.events.splice(0, state.events.length - MAX_EVENTS);
});

chrome.debugger.onDetach.addListener((source, reason) => {
  if (!attached.has(source.tabId)) return;
  attached.delete(source.tabId);
  if (reason === "canceled_by_user") {
    lastError = "debugging was cancelled from Chrome's bar; OpenBrowse re-attaches on its next browser tool";
    rememberStatus();
  }
});

async function attach(tabId) {
  let state = attached.get(tabId);
  if (!state) {
    try {
      await chrome.debugger.attach({ tabId }, "1.3");
    } catch (error) {
      const text = String(error?.message ?? error);
      // Already attached by this extension (e.g. after a service-worker restart): keep going.
      if (!/already attached/i.test(text)) throw new Error(`cannot debug this tab: ${text}`);
    }
    state = { events: [], lastUsed: Date.now() };
    attached.set(tabId, state);
    for (const method of DOMAINS) {
      await chrome.debugger.sendCommand({ tabId }, method, {}).catch(() => {});
    }
    chrome.alarms.create(IDLE_ALARM, { periodInMinutes: 1 });
  }
  state.lastUsed = Date.now();
  return state;
}

async function detach(tabId) {
  if (!attached.has(tabId)) return;
  attached.delete(tabId);
  await chrome.debugger.detach({ tabId }).catch(() => {});
}

async function detachIdle() {
  const now = Date.now();
  for (const [tabId, state] of attached) {
    if (now - state.lastUsed > IDLE_DETACH_MS) await detach(tabId);
  }
  if (!attached.size) chrome.alarms.clear(IDLE_ALARM);
}

chrome.tabs.onRemoved.addListener((tabId) => attached.delete(tabId));

async function handleTool(message) {
  const method = message.method;
  const params = message.params ?? {};
  let result;
  switch (method) {
    case "tabs_context": {
      const tabs = await chrome.tabs.query({});
      const selected = await selectedTab();
      result = {
        running: true,
        backend: "extension",
        browser: browserName(),
        tabs: tabs.map((tab) => ({
          id: tab.id,
          title: tab.title ?? "",
          url: tab.url ?? "",
          windowId: tab.windowId,
          active: tab.active,
          debugging: attached.has(tab.id),
        })),
        selected: selected
          ? { id: selected.id, title: selected.title ?? "", url: selected.url ?? "" }
          : null,
      };
      break;
    }
    case "tabs_create": {
      const tab = await chrome.tabs.create({
        url: params.url || "about:blank",
        active: true,
      });
      await selectTab(tab);
      result = {
        id: tab.id,
        url: tab.url || tab.pendingUrl || params.url || "about:blank",
      };
      break;
    }
    case "tabs_select": {
      const id = Number(params.tab_id);
      if (!Number.isFinite(id)) throw new Error("tab_id is required");
      const tab = await chrome.tabs.get(id);
      await selectTab(tab);
      result = { selected: { id: tab.id, title: tab.title ?? "", url: tab.url ?? "" } };
      break;
    }
    case "tabs_close": {
      const selected = await selectedTab();
      const id = params.tab_id ? Number(params.tab_id) : selected?.id;
      if (!Number.isFinite(id)) throw new Error("no tab selected");
      await detach(id);
      await chrome.tabs.remove(id);
      if (selected?.id === id) {
        await chrome.storage.local.remove(["selectedTabId"]);
      }
      result = { closed: id };
      break;
    }
    case "navigate": {
      const url = String(params.url ?? "");
      if (!/^(https?|file):\/\//i.test(url) && url !== "about:blank") {
        throw new Error("navigate requires an http(s):// or file:// URL");
      }
      const tab = await ensureTab();
      await chrome.tabs.update(tab.id, { url });
      const updated = await waitComplete(tab.id);
      await selectTab(updated);
      result = { title: updated.title ?? "", url: updated.url ?? url };
      break;
    }
    case "cdp_attach": {
      const tab = params.tabId ? await chrome.tabs.get(Number(params.tabId)) : await ensureTab();
      if (/^(chrome|edge|about:devtools|chrome-extension):/i.test(tab.url ?? "") || /chromewebstore\.google\.com/.test(tab.url ?? "")) {
        throw new Error(`Chrome does not allow debugging ${tab.url}; navigate the tab to a normal page first`);
      }
      await attach(tab.id);
      result = { tabId: tab.id, url: tab.url ?? "" };
      break;
    }
    case "cdp_send": {
      const tabId = Number(params.tabId);
      await attach(tabId);
      result = await chrome.debugger.sendCommand({ tabId }, String(params.method), params.params ?? {});
      result = result ?? {};
      break;
    }
    case "cdp_events": {
      const tabId = Number(params.tabId);
      const state = await attach(tabId);
      result = { events: state.events.slice() };
      if (params.clear) state.events.length = 0;
      break;
    }
    case "cdp_detach": {
      await detach(Number(params.tabId));
      result = { detached: true };
      break;
    }
    case "close_browser": {
      const ids = [...attached.keys()];
      for (const id of ids) await detach(id);
      result = {
        closed: false,
        detached: ids.length,
        message: "The extension backend uses your existing Chrome; OpenBrowse detached from its tabs. Close Chrome yourself if needed.",
      };
      break;
    }
    default:
      throw new Error(`unknown browser tool ${method}`);
  }
  port?.postMessage({
    type: "tool_response",
    requestId: message.requestId,
    result,
  });
}

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === "status") {
    sendResponse(status());
    return false;
  }
  if (message?.type === "reconnect") {
    if (port) {
      port.disconnect();
      port = null;
    }
    connectNative();
    sendResponse(status());
    return false;
  }
  return false;
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === RECONNECT_ALARM) connectNative();
  if (alarm.name === IDLE_ALARM) detachIdle();
});
chrome.runtime.onStartup.addListener(connectNative);
chrome.runtime.onInstalled.addListener(connectNative);
connectNative();
