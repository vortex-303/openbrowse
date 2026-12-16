const HOST_NAME = "com.openbrowse.browser";
const RECONNECT_MS = 1500;
const PIN_BADGE_COLOR = "#8b5cf6";
const GROUP_COLORS = ["purple", "cyan", "green", "pink", "yellow", "red", "blue"];
const GROUP_HEX = {
  purple: "#a78bfa",
  cyan: "#22d3ee",
  green: "#4ade80",
  pink: "#f472b6",
  yellow: "#facc15",
  red: "#f87171",
  blue: "#60a5fa",
};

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

// ---- Groups: stable numbers in a registry, pin = focus on one numbered group ----
async function registry() {
  const { groupRegistry } = await chrome.storage.local.get("groupRegistry");
  return groupRegistry && typeof groupRegistry === "object" ? groupRegistry : {};
}

async function setRegistry(reg) {
  await chrome.storage.local.set({ groupRegistry: reg });
}

// Drop numbers whose Chrome group no longer exists (group dissolved, tab closed, …).
// One query() membership check instead of per-group get(): a transient failure
// must not strip numbers or wipe the pin.
async function reconcileRegistry() {
  const reg = await registry();
  const alive = new Set((await chrome.tabGroups.query({})).map((g) => g.id));
  let changed = false;
  for (const [num, gid] of Object.entries(reg)) {
    if (!alive.has(gid)) {
      delete reg[num];
      changed = true;
    }
  }
  if (changed) await setRegistry(reg);
  return reg;
}

async function numberForGroupId(groupId) {
  const reg = await reconcileRegistry();
  for (const [num, gid] of Object.entries(reg)) if (gid === groupId) return Number(num);
  return null;
}

async function nextGroupNumber() {
  const reg = await reconcileRegistry();
  let n = 1;
  while (reg[String(n)] !== undefined) n += 1;
  return n;
}

async function groupByNumber(number) {
  const reg = await reconcileRegistry();
  const groupId = reg[String(number)];
  if (groupId === undefined) return null;
  const alive = (await chrome.tabGroups.query({})).some((g) => g.id === groupId);
  return alive ? groupId : null;
}

async function groupTitle(number, title) {
  return `#${number}` + (title ? ` ${title}` : "");
}

async function createGroup(tabIds, title, number, color) {
  const tabs = await Promise.all(tabIds.map((id) => chrome.tabs.get(id)));
  if (!tabs.length) throw new Error("tabs_group requires tab_ids");
  const windowId = tabs[0].windowId;
  if (tabs.some((t) => t.windowId !== windowId)) throw new Error("tabs_group: all tabs must be in the same window");
  const num = number === undefined ? await nextGroupNumber() : Number(number);
  if (!Number.isFinite(num) || num < 1) throw new Error("group number must be a positive integer");
  if (number !== undefined) {
    const reg = await reconcileRegistry();
    if (reg[String(num)] !== undefined) throw new Error(`group #${num} already exists`);
  }
  for (const t of tabs) {
    if (t.groupId !== undefined && t.groupId !== chrome.tabGroups.TAB_GROUP_ID_NONE) await chrome.tabs.ungroup(t.id);
  }
  const groupId = await chrome.tabs.group({ tabIds });
  let col = color;
  if (!col) {
    const used = new Set((await chrome.tabGroups.query({})).map((g) => g.color));
    col = GROUP_COLORS.find((c) => !used.has(c)) ?? GROUP_COLORS[0];
  }
  const gTitle = await groupTitle(num, title);
  await chrome.tabGroups.update(groupId, { color: col, title: gTitle });
  const reg = await registry();
  reg[String(num)] = groupId;
  await setRegistry(reg);
  return { number: num, groupId, color: col, title: gTitle };
}

async function groupInfo(number) {
  const groupId = await groupByNumber(number);
  if (groupId === null) throw new Error(`no group #${number}`);
  const group = await chrome.tabGroups.get(groupId);
  const tabs = await chrome.tabs.query({ groupId });
  const { selectedTabId } = await chrome.storage.local.get("selectedTabId");
  return {
    number,
    title: group.title,
    color: group.color,
    hex: GROUP_HEX[group.color] ?? PIN_BADGE_COLOR,
    windowId: group.windowId,
    selected: typeof selectedTabId === "number" && tabs.some((t) => t.id === selectedTabId) ? selectedTabId : null,
    active: (tabs.find((t) => t.active) || {}).id ?? null,
    tabs: tabs.map((t) => ({ id: t.id, title: t.title ?? "", url: t.url ?? "", active: t.active })),
  };
}

async function pinInfo() {
  const { pinnedGroupNumber } = await chrome.storage.local.get("pinnedGroupNumber");
  if (typeof pinnedGroupNumber !== "number") return null;
  const groupId = await groupByNumber(pinnedGroupNumber);
  if (groupId === null) {
    await chrome.storage.local.remove("pinnedGroupNumber");
    return null;
  }
  const group = await chrome.tabGroups.get(groupId);
  return { number: pinnedGroupNumber, title: group.title, color: group.color, hex: GROUP_HEX[group.color] ?? PIN_BADGE_COLOR };
}

// Pin target for a pin_set: explicit number, groupId, or the group of a tab (creating one if needed).
async function resolvePinNumber(params) {
  if (params.number !== undefined) {
    const num = Number(params.number);
    if (await groupByNumber(num) === null) throw new Error(`no group #${num}`);
    return num;
  }
  if (params.groupId !== undefined) {
    const num = await numberForGroupId(Number(params.groupId));
    if (num === null) throw new Error("unknown group");
    return num;
  }
  const tab = await chrome.tabs.get(Number(params.tabId));
  if (tab.groupId !== undefined && tab.groupId !== chrome.tabGroups.TAB_GROUP_ID_NONE) {
    const num = await numberForGroupId(tab.groupId);
    if (num !== null) return num;
  }
  const created = await createGroup([tab.id], "", undefined, undefined);
  return created.number;
}

async function updatePinBadge() {
  const info = await pinInfo();
  if (info) {
    await chrome.action.setBadgeText({ text: `#${info.number}` });
    await chrome.action.setBadgeBackgroundColor({ color: info.hex });
    await chrome.action.setTitle({ title: `OpenBrowse — pinned to group ${info.title}` });
  } else {
    await chrome.action.setBadgeText({ text: "" });
    await chrome.action.setTitle({ title: "OpenBrowse Browser" });
  }
}

async function setPin(number) {
  await chrome.storage.local.set({ pinnedGroupNumber: number });
  await updatePinBadge();
}

async function clearPin() {
  await chrome.storage.local.remove("pinnedGroupNumber");
  await updatePinBadge();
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
      const reg = await reconcileRegistry();
      const numById = new Map(Object.entries(reg).map(([n, g]) => [g, Number(n)]));
      const pin = await pinInfo();
      const { selectedTabId } = await chrome.storage.local.get("selectedTabId");
      const groups = [];
      for (const g of await chrome.tabGroups.query({})) {
        const num = numById.get(g.id);
        if (num === undefined) continue;
        const inGroup = await chrome.tabs.query({ groupId: g.id });
        groups.push({
          number: num,
          title: g.title,
          color: g.color,
          pinned: pin?.number === num,
          selected: inGroup.some((t) => t.id === selectedTabId) ? selectedTabId : null,
          tabIds: inGroup.map((t) => t.id),
        });
      }
      groups.sort((a, b) => a.number - b.number);
      result = {
        running: true,
        backend: "extension",
        browser: browserName(),
        pinned_group: pin?.number ?? null,
        groups,
        tabs: tabs.map((tab) => ({
          id: tab.id,
          title: tab.title ?? "",
          url: tab.url ?? "",
          windowId: tab.windowId,
          active: tab.active,
          debugging: attached.has(tab.id),
          group: numById.get(tab.groupId) ?? null,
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
      // Agent-opened tabs live in the numbered OpenBrowse group; group_number joins
      // (or creates) that numbered group instead; group:false opts out entirely.
      if (params.group !== false) {
        try {
          const wanted = Number(params.group_number);
          if (Number.isFinite(wanted) && wanted >= 1) {
            const existing = await groupByNumber(wanted);
            result.grouped = existing !== null
              ? (await chrome.tabs.group({ tabIds: [tab.id], groupId: existing }), wanted)
              : (await createGroup([tab.id], undefined, wanted)).number;
          } else {
            const groups = await chrome.tabGroups.query({});
            // Groups are titled "#N OpenBrowse" by the registry — match the suffix, not the bare name.
            const open = groups.find((g) => g.title === "OpenBrowse" || g.title.endsWith(" OpenBrowse"));
            if (open) {
              await chrome.tabs.group({ tabIds: [tab.id], groupId: open.id });
            } else {
              await createGroup([tab.id], "OpenBrowse");
            }
            result.grouped = true;
          }
        } catch (error) {
          result.grouped = false;
          result.group_error = String(error && error.message || error);
        }
      }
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
      const bound = params.tabId ? await chrome.tabs.get(Number(params.tabId)) : null;
      const tab = bound ?? await ensureTab();
      await chrome.tabs.update(tab.id, { url });
      const updated = await waitComplete(tab.id);
      if (!bound) await selectTab(updated);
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
    case "tabs_group": {
      const tabIds = (params.tab_ids || []).map(Number).filter(Number.isFinite);
      result = await createGroup(tabIds, params.title, params.number, params.color);
      break;
    }
    case "group_info": {
      result = await groupInfo(Number(params.number));
      break;
    }
    case "tabs_ungroup": {
      const number = Number(params.number);
      const pin = await pinInfo();
      if (pin?.number === number) throw new Error(`group #${number} is pinned; tabs_unpin first`);
      const groupId = await groupByNumber(number);
      if (groupId === null) throw new Error(`no group #${number}`);
      for (const t of await chrome.tabs.query({ groupId })) await chrome.tabs.ungroup(t.id);
      const reg = await registry();
      delete reg[String(number)];
      await setRegistry(reg);
      result = { ungrouped: number };
      break;
    }
    case "pin_set": {
      const number = await resolvePinNumber(params);
      await setPin(number);
      result = { pinned_group: number };
      break;
    }
    case "pin_get": {
      result = { pinned: await pinInfo() };
      break;
    }
    case "pin_clear": {
      await clearPin();
      result = { pinned: null };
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
  if (message?.type === "pin_get") {
    pinInfo().then((info) => sendResponse({ pinned: info }));
    return true;
  }
  if (message?.type === "pin") {
    const work = message.pin
      ? resolvePinNumber({ tabId: Number(message.tabId) }).then(setPin)
      : clearPin();
    work
      .then(pinInfo)
      .then((info) => sendResponse({ pinned: info }));
    return true;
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
// One-shot migration from the tab-pin era: drop legacy keys and dissolve the
// bare "🤖 agent" groups the old code created (numbered groups are titled "#N …").
async function migrateLegacy() {
  const legacy = await chrome.storage.local.get(["pinnedTabId", "pinGroupError"]);
  if (legacy.pinnedTabId !== undefined || legacy.pinGroupError !== undefined) {
    await chrome.storage.local.remove(["pinnedTabId", "pinGroupError"]);
  }
  const stale = (await chrome.tabGroups.query({})).filter((g) => g.title === "🤖 agent");
  for (const g of stale) {
    for (const t of await chrome.tabs.query({ groupId: g.id })) await chrome.tabs.ungroup(t.id);
  }
}

chrome.runtime.onStartup.addListener(connectNative);
chrome.runtime.onInstalled.addListener(connectNative);
migrateLegacy().then(updatePinBadge);
connectNative();
