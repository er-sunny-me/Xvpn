const { invoke } = window.__TAURI__.tauri;
const { listen } = window.__TAURI__.event;

let isConnected = false;

window.addEventListener("DOMContentLoaded", () => {
  const toggleBtn = document.getElementById("toggle-btn");
  const ipInput = document.getElementById("server-ip");
  const pskInput = document.getElementById("psk-key");
  const toggleKeyBtn = document.getElementById("toggle-key");
  const statusText = document.getElementById("status-text");
  const logText = document.getElementById("log-text");

  toggleKeyBtn.addEventListener("click", () => {
    const hidden = pskInput.type === "password";
    pskInput.type = hidden ? "text" : "password";
    toggleKeyBtn.textContent = hidden ? "Hide" : "Show";
  });

  const setDisconnectedUi = (message = "") => {
    isConnected = false;
    toggleBtn.textContent = "Connect";
    toggleBtn.className = "btn-connect";
    statusText.textContent = "Disconnected";
    statusText.className = "status-disconnected";
    logText.textContent = message;
    ipInput.disabled = false;
    pskInput.disabled = false;
  };

  const setConnectedUi = (message = "Encrypted tunnel active") => {
    isConnected = true;
    toggleBtn.textContent = "Disconnect";
    toggleBtn.className = "btn-connect btn-disconnect";
    statusText.textContent = "Connected";
    statusText.className = "status-connected";
    logText.textContent = message;
    ipInput.disabled = true;
    pskInput.disabled = true;
  };

  invoke("get_saved_ip")
    .then((savedIp) => {
      if (savedIp) ipInput.value = savedIp;
    })
    .catch((e) => {
      logText.textContent = "Could not load saved server: " + e;
    });

  invoke("get_saved_psk")
    .then((savedPsk) => {
      if (savedPsk) pskInput.value = savedPsk;
    })
    .catch(() => {});

  listen("vpn-log", (event) => {
    logText.textContent = event.payload;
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
    const psk = pskInput.value.trim();
    if (!ip) {
      logText.textContent = "Please enter your VPN server IP or domain.";
      ipInput.focus();
      return;
    }
    if (!psk) {
      logText.textContent = "Please paste your 64-char hex encryption key.";
      pskInput.focus();
      return;
    }

    toggleBtn.disabled = true;
    statusText.textContent = "Connecting...";
    statusText.className = "status-connecting";
    ipInput.disabled = true;
    pskInput.disabled = true;

    try {
      await invoke("connect_vpn", { ip, psk });
      setConnectedUi("Encrypted tunnel active");
    } catch (e) {
      setDisconnectedUi("Error: " + e);
    } finally {
      toggleBtn.disabled = false;
    }
  });
});
