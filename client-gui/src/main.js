const { invoke } = window.__TAURI__.tauri;
const { listen } = window.__TAURI__.event;

let isConnected = false;

window.addEventListener("DOMContentLoaded", () => {
  const toggleBtn = document.getElementById("toggle-btn");
  const ipInput = document.getElementById("server-ip");
  const statusText = document.getElementById("status-text");
  const logText = document.getElementById("log-text");

  const setDisconnectedUi = (message = "") => {
    isConnected = false;
    toggleBtn.textContent = "Connect";
    toggleBtn.className = "btn-connect";
    statusText.textContent = "Disconnected";
    statusText.className = "status-disconnected";
    logText.textContent = message;
    ipInput.disabled = false;
  };

  const setConnectedUi = (message = "Tunnel active") => {
    isConnected = true;
    toggleBtn.textContent = "Disconnect";
    toggleBtn.className = "btn-connect btn-disconnect";
    statusText.textContent = "Connected";
    statusText.className = "status-connected";
    logText.textContent = message;
    ipInput.disabled = true;
  };

  // Load saved server address from Rust backend
  invoke("get_saved_ip")
    .then((savedIp) => {
      if (savedIp) ipInput.value = savedIp;
    })
    .catch((e) => {
      logText.textContent = "Could not load saved server: " + e;
    });

  // Listen for backend status/log events
  listen("vpn-log", (event) => {
    logText.textContent = event.payload;
  });

  // Sync UI if backend detects tunnel stopped unexpectedly
  listen("vpn-state", (event) => {
    if (event.payload === "disconnected" && isConnected) {
      setDisconnectedUi("Disconnected");
    }
  });

  toggleBtn.addEventListener("click", async () => {
    if (isConnected) {
      toggleBtn.disabled = true;
      statusText.textContent = "Disconnecting...";
      statusText.className = "status-connecting";
      logText.textContent = "Stopping tunnel and cleaning up routes...";

      try {
        await invoke("disconnect_vpn");
        setDisconnectedUi("");
      } catch (e) {
        logText.textContent = "Error disconnecting: " + e;
      } finally {
        toggleBtn.disabled = false;
      }
      return;
    }

    const ip = ipInput.value.trim();
    if (!ip) {
      logText.textContent = "Please enter your VPN server IP or domain.";
      ipInput.focus();
      return;
    }

    toggleBtn.disabled = true;
    statusText.textContent = "Connecting...";
    statusText.className = "status-connecting";
    ipInput.disabled = true;

    try {
      await invoke("connect_vpn", { ip });
      setConnectedUi("Tunnel active");
    } catch (e) {
      setDisconnectedUi("Error: " + e);
    } finally {
      toggleBtn.disabled = false;
    }
  });
});
