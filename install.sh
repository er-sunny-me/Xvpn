#!/bin/bash
# Xvpn Server — 1-command setup (Ubuntu / Debian, x86_64 & ARM64)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo bash
#
# Optional custom port:
#   curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo XVPN_PORT=51821 bash
set -euo pipefail

PORT="${XVPN_PORT:-51820}"
REPO="https://github.com/er-sunny-me/Xvpn.git"
DIR="/opt/xvpn"
BIN="/usr/local/bin/xvpn-server"
KEY_FILE="/etc/xvpn/psk.key"

echo "==========================================="
echo " Xvpn Server — 1-Command Setup"
echo "==========================================="

if [ "$(id -u)" -ne 0 ]; then
  echo "Run with sudo:  curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo bash"
  exit 1
fi

# 1. Dependencies (non-interactive, no debconf prompts)
echo "[1/6] Installing dependencies..."
export DEBIAN_FRONTEND=noninteractive
echo "iptables-persistent iptables-persistent/autosave_v4 boolean true" | debconf-set-selections 2>/dev/null || true
echo "iptables-persistent iptables-persistent/autosave_v6 boolean true" | debconf-set-selections 2>/dev/null || true
apt-get update -qq
apt-get install -y -qq ca-certificates git curl build-essential pkg-config libssl-dev iproute2 iptables iptables-persistent >/dev/null

# 2. Rust toolchain (ensure >= 1.85 for Rust edition 2024)
echo "[2/6] Checking Rust toolchain..."
export CARGO_HOME="/root/.cargo" RUSTUP_HOME="/root/.rustup"
export PATH="$CARGO_HOME/bin:$PATH"
if ! command -v rustup >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null
else
  rustup update --no-self-update stable >/dev/null 2>&1 || true
fi
rustup default stable >/dev/null 2>&1 || true
echo "    $(rustc --version)"

# 3. Get / update latest code cleanly
echo "[3/6] Fetching latest Xvpn code..."
if [ -d "$DIR/.git" ]; then
  git -C "$DIR" fetch -q --depth 1 origin main
  git -C "$DIR" reset -q --hard origin/main
else
  rm -rf "$DIR"
  git clone -q --depth 1 "$REPO" "$DIR"
fi

# 4. Build server only (Windows client/GUI skipped on Linux)
echo "[4/6] Building server (first build takes 2-4 minutes)..."
cd "$DIR"
cargo build --release -p server
install -m 755 target/release/server "$BIN"

# 5. Networking: IP forwarding + NAT + MSS clamping + firewall
echo "[5/6] Configuring network..."
echo "net.ipv4.ip_forward = 1" > /etc/sysctl.d/99-xvpn.conf
sysctl -q -p /etc/sysctl.d/99-xvpn.conf

IFACE="$(ip route show default | awk '/^default/ {print $5; exit}')"
if [ -z "$IFACE" ]; then
  echo "ERROR: Could not detect default network interface."
  exit 1
fi
iptables -t nat -D POSTROUTING -s 10.8.0.0/24 -o "$IFACE" -j MASQUERADE 2>/dev/null || true
iptables -t nat -A POSTROUTING -s 10.8.0.0/24 -o "$IFACE" -j MASQUERADE
iptables -D FORWARD -s 10.8.0.0/24 -j ACCEPT 2>/dev/null || true
iptables -A FORWARD -s 10.8.0.0/24 -j ACCEPT
iptables -D FORWARD -d 10.8.0.0/24 -m state --state RELATED,ESTABLISHED -j ACCEPT 2>/dev/null || true
iptables -A FORWARD -d 10.8.0.0/24 -m state --state RELATED,ESTABLISHED -j ACCEPT
iptables -t mangle -D FORWARD -p tcp --tcp-flags SYN,RST SYN -j TCPMSS --clamp-mss-to-pmtu 2>/dev/null || true
iptables -t mangle -A FORWARD -p tcp --tcp-flags SYN,RST SYN -j TCPMSS --clamp-mss-to-pmtu
netfilter-persistent save >/dev/null 2>&1 || true

if command -v ufw >/dev/null 2>&1 && ufw status | grep -q "Status: active"; then
  ufw allow "$PORT/udp" >/dev/null
fi

# 6. Encryption key (preserved on updates) + systemd service
echo "[6/6] Configuring encryption key & starting service..."
mkdir -p /etc/xvpn
chmod 700 /etc/xvpn
if [ ! -s "$KEY_FILE" ]; then
  "$BIN" --generate-key > "$KEY_FILE"
  chmod 600 "$KEY_FILE"
  echo "    Generated new 256-bit encryption key at $KEY_FILE"
else
  chmod 600 "$KEY_FILE"
  echo "    Keeping existing encryption key at $KEY_FILE"
fi
PSK_VALUE="$(cat "$KEY_FILE")"

cat > /etc/systemd/system/xvpn.service <<EOF
[Unit]
Description=Xvpn Encrypted Server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=root
ExecStart=$BIN --host 0.0.0.0 --port $PORT --psk-file $KEY_FILE
Restart=always
RestartSec=5
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable -q xvpn.service
systemctl restart xvpn.service
sleep 2

IP="$(curl -fsS -m 5 https://api.ipify.org 2>/dev/null || hostname -I | awk '{print $1}')"
echo "==========================================="
if systemctl is-active --quiet xvpn.service; then
  echo " Xvpn Server is LIVE (XChaCha20-Poly1305)"
else
  echo " Service failed to start — check: journalctl -u xvpn -n 50"
  exit 1
fi
echo " Server IP : $IP"
echo " Port      : $PORT/udp"
echo " Interface : $IFACE"
echo " Key file  : $KEY_FILE"
echo " Client PSK: $PSK_VALUE"
echo ""
echo " Paste Client PSK into Xvpn.exe / GUI on first run."
echo " IMPORTANT: Open UDP port $PORT in AWS Security Group."
echo ""
echo " Logs   : journalctl -u xvpn -f"
echo " Restart: systemctl restart xvpn"
echo " Update : run this same command again"
echo "==========================================="
