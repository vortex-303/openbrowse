let currentTab = null;

function render(status) {
  document.getElementById("status").textContent = status.connected ? "connected" : "disconnected";
  document.getElementById("status").className = status.connected ? "ok" : "bad";
  document.getElementById("browser").textContent = status.browser || "—";
  if (status.error) {
    document.getElementById("status").textContent = "disconnected";
    document.getElementById("status").className = "bad";
    document.getElementById("browser").textContent = status.error;
  }
}

function renderPin(info) {
  const el = document.getElementById("pin");
  const btn = document.getElementById("pin-toggle");
  if (info == null) {
    el.textContent = "none";
    el.className = "";
    btn.textContent = "Pin this tab's group to the agent";
    btn.classList.remove("pinned");
  } else {
    el.textContent = "group " + info.title;
    el.className = "ok";
    btn.textContent = "Unpin — release the agent focus";
    btn.classList.add("pinned");
  }
}

function refresh() {
  chrome.runtime.sendMessage({ type: "status" }, render);
  chrome.tabs.query({ active: true, lastFocusedWindow: true }).then(([tab]) => {
    currentTab = tab || null;
    document.getElementById("tab").textContent = tab?.title || tab?.url || "—";
    chrome.runtime.sendMessage({ type: "pin_get" }, (r) => renderPin(r?.pinned ?? null));
  });
}

refresh();

document.getElementById("reconnect").addEventListener("click", () => {
  chrome.runtime.sendMessage({ type: "reconnect" }, refresh);
});

document.getElementById("pin-toggle").addEventListener("click", () => {
  const btn = document.getElementById("pin-toggle");
  const pinned = btn.classList.contains("pinned");
  if (!pinned && currentTab == null) return;
  chrome.runtime.sendMessage({ type: "pin", pin: !pinned, tabId: currentTab?.id }, (r) => {
    renderPin(r?.pinned ?? null);
  });
});
