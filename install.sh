#!/bin/bash
# Xvpn Server — 1-command setup
# Usage (on your Linux server / VPS):
#   curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo bash
#
# Optional: change port ->  curl ... | sudo XVPN_PORT=51821 bash
set -e

PORT="${XVPN_PORT:-51820}"
REPO="https://github.com/er-sunny-me/Xvpn.git"
DIR="/opt/xvpn"
BIN="/usr/local/bin/xvpn-server"

echo "==========================================="
echo " Xvpn Server — 1-Command Setup"
echo "==========================================="

if [ "$(id -u)" -ne 0 ]; then
  echo "❌ Run with sudo:  curl -fsSL https://raw.githubusercontent.com/er-sunny-me/Xvpn/main/install.sh | sudo bash"
  exit 1
fi

# 1. Dependencies
echo "[1/6] Installing dependencies..."
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq git curl build-essential pkg-config libssl-dev iptables iptables-persistent >/dev/null

# 2. Rust (only if missing)
echo "[2/6] Checking Rust..."
export CARGO_HOME="/root/.cargo" RUSTUP_HOME="/root/.rustup"
export PATH="$CARGO_HOME/bin:$PATH"
if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
fi
echo "    $(cargo --version)"

# 3. Get / update code
echo "[3/6] Getting Xvpn code..."
if [ -d "$DIR/.git" ]; then
  git -C "$DIR" pull -q
else
  rm -rf "$DIR"
  git clone -q --depth 1 "$REPO" "$DIR"
fi

# 4. Build server only (client/GUI not needed on server)
echo "[4/6] Building server (first time takes a few minutes)..."
cd "$DIR"
cargo build --release -p server
install -m 755 target/release/server "$BIN"

# 5. Networking: IP forwarding + NAT + firewall
echo "[5/6] Configuring network..."
echo "net.ipv4.ip_forward = 1" > /etc/sysctl.d/99-xvpn.conf
sysctl -q -p /etc/sysctl.d/99-xvpn.conf

IFACE="$(ip route | awk '/^default/ {print $5; exit}')"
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

# 6. systemd service (auto-start on boot)
echo "[6/6] Starting service..."
cat > /etc/systemd/system/xvpn.service <<EOF
[Unit]
Description=Xvpn Server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=root
ExecStart=$BIN --host 0.0.0.0 --port $PORT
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

IP="$(curl -fsS -m 5 https://api.ipify.org || hostname -I | awk '{print $1}')"
echo "==========================================="
if systemctl is-active --quiet xvpn.service; then
  echo " ✅ Xvpn Server is LIVE"
else
  echo " ⚠️  Service not active — check: journalctl -u xvpn -n 50"
fi
echo " Server IP : $IP"
echo " Port      : $PORT/udp"
echo ""
echo " ⚠️  IMPORTANT: Open UDP port $PORT in your cloud"
echo "    firewall / AWS Security Group, or clients"
echo "    will time out."
echo ""
echo " Logs   : journalctl -u xvpn -f"
echo " Restart: systemctl restart xvpn"
echo " Update : run this same 1 command again"
echo "==========================================="
