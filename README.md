<div align="center">
  <h1>🔒 Xvpn</h1>
  <p><strong>A lightweight, educational VPN prototype written in Rust.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/Language-Rust-orange.svg" alt="Rust">
    <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-blue.svg" alt="Platform">
    <img src="https://img.shields.io/badge/License-MIT-green.svg" alt="License">
  </p>
</div>

## ⚠️ Disclaimer & Security Warning

**This project is for educational purposes only.** It was built to learn and understand how VPNs work — how TUN/Wintun virtual adapters, NAT, and routing work under the hood.

> [!TIP]
> **Now encrypted with XChaCha20-Poly1305 (256-bit PSK)!** Every UDP packet uses a random 128-bit session ID + monotonic 64-bit counter (192-bit nonce), direction-bound Poly1305 authentication (blocks tampering & reflection), and a 64-packet sliding anti-replay window.
> Still, treat Xvpn as an educational project (no automatic key exchange / forward secrecy like WireGuard's Noise IK yet).

If you use this software for anything illegal or harmful, that is entirely your own responsibility. Use it only to learn and experiment on your own servers.

## 🚀 Overview

**Xvpn** is a simple, fast Rust VPN prototype with:
- A standalone Windows **CLI client** (`Xvpn.exe`) with an embedded Wintun driver.
- A native Windows **Tauri GUI client** (`client-gui/`).
- A Linux **UDP ↔ TUN server** (`server/`) with automated 1-command deployment via `install.sh`.

## 📁 What's in the Repository?

- **`shared/`**: Shared wire protocol (`bincode` fixed-int serialization with bounded decoding), **XChaCha20-Poly1305 AEAD encryption**, anti-replay window, and IPv4 packet validation helpers.
- **`server/`**: Linux VPN server with per-virtual-IP routing table, session expiry, and IPv4 packet validation.
- **`client-core/`**: Shared Windows client library (Wintun lifecycle, UAC elevation via `ShellExecuteW`, verified DLL extraction, routing/DNS management, clean stoppable tunnel loops).
- **`client-cli/`**: Standalone Windows CLI client (`Xvpn.exe`) and UDP RTT benchmark tool.
- **`client-gui/`**: Tauri v1.5 desktop GUI client for Windows.
- **`install.sh`**: Automated 1-command Linux server setup (builds server, configures IP forwarding, NAT, MSS clamping, and `xvpn` systemd service).
- **`build.bat`**: Builds the standalone Windows CLI client (`Xvpn.exe`).

---

## 🛠️ Step-by-Step Setup Guide

### 1. Server Setup (AWS / Linux VPS) — 1 Command

SSH into your server and run **one command**. It installs dependencies, builds the server, sets up NAT + IP forwarding + MSS clamping, and starts Xvpn as a systemd service:

```bash
curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo bash
```

> [!CAUTION]
> **CRITICAL FIREWALL REQUIREMENT**: Open inbound **UDP port 51820** in your AWS Security Group (or VPS firewall). If you skip this, the client will time out and fail to connect.

- Update later: run the same 1 command again.
- Logs: `journalctl -u xvpn -f`
- Restart: `systemctl restart xvpn`
- Custom port: `curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo XVPN_PORT=51821 bash`

### 2. Client Setup (Windows)

#### Option A: Standalone CLI (`Xvpn.exe`)
1. Download **`Xvpn.exe`** from [Releases](../../releases/latest) (or run `build.bat` to build locally).
2. Double-click **`Xvpn.exe`**.
3. Allow Administrator privileges when Windows shows the UAC prompt (required to create the virtual network adapter and update routes).
4. **First Run:** Enter your server IP or domain and your 64-char hex encryption key (from `sudo cat /etc/xvpn/psk.key` on your server). They are saved to `server.txt` and `psk.txt` next to `Xvpn.exe`.
5. You are connected! Press `Ctrl+C` to disconnect and restore routes/DNS.

You can also pass explicit arguments (or set `XVPN_PSK`):
```powershell
.\Xvpn.exe generate-key
.\Xvpn.exe connect --server <SERVER_IP> --port 51820 --psk <64_HEX_KEY>
.\Xvpn.exe benchmark udp --host <SERVER_IP> --port 51820 --psk <64_HEX_KEY> --packets 1000 --payload 64
```

#### Option B: Desktop GUI (`client-gui`)
```powershell
cd client-gui
npm install
npm run tauri build
```

---

## 🚑 Troubleshooting & Common Problems

> [!WARNING]
> **Error: "Server not responding (timeout)"**
> - **Cause:** The client sent a ping to the server, but got no reply.
> - **Solution:** Verify **Inbound UDP Port 51820** is open in your cloud firewall / Security Group, check `systemctl status xvpn`, and confirm the server IP is correct.

> [!IMPORTANT]
> **Error: "Admin privileges required" / UAC cancelled**
> - **Cause:** Xvpn must run as Administrator to create the `Wintun` virtual adapter and modify Windows routing tables.
> - **Solution:** Run it again and click "Yes" on the UAC prompt.

> [!NOTE]
> **Problem: "I entered the wrong IP on the first run!"**
> - **Solution:** Edit or delete `server.txt` next to `Xvpn.exe` to enter a new server IP.

> [!WARNING]
> **Problem: "Connected, but internet doesn't work!"**
> - **Solution:** SSH into your Linux server and verify:
>   - `cat /proc/sys/net/ipv4/ip_forward` outputs `1`
>   - `iptables -t nat -L POSTROUTING -v -n` has the `MASQUERADE` rule for `10.8.0.0/24`
>   - `iptables -L FORWARD -v -n` allows `10.8.0.0/24`
>   - If missing, re-run the `install.sh` command above.

## 📝 License

This project is licensed under the [MIT License](LICENSE).
