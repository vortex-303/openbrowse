function render(status) {
  document.getElementById("status").textContent = status.connected ? "connected" : "disconnected";
  document.getElementById("status").className = status.connected ? "ok" : "bad";
  document.getElementById("browser").textContent = status.browser || "—";
  if (status.error) {
    document.getElementById("status").textContent = "disconnected";
    document.getElementById("status").className = "bad";
    document.getElementById("browser").textContent = status.error;
  }
  chrome.tabs.query({ active: true, lastFocusedWindow: true }).then(([tab]) => {
    document.getElementById("tab").textContent = tab?.title || tab?.url || "—";
  });
}

chrome.runtime.sendMessage({ type: "status" }, render);

document.getElementById("reconnect").addEventListener("click", () => {
  chrome.runtime.sendMessage({ type: "reconnect" }, render);
});
