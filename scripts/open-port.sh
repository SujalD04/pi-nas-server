#!/usr/bin/env bash
# Opens the HTTP port on the Raspberry Pi firewall (ufw), if ufw is installed and active.
# Usage: sudo ./scripts/open-port.sh [port]
set -euo pipefail

PORT="${1:-8080}"

if command -v ufw >/dev/null 2>&1; then
  echo "==> Allowing TCP port ${PORT} through ufw..."
  ufw allow "${PORT}/tcp" comment "pi-nas-server"
  ufw status numbered
else
  echo "ufw is not installed. Port ${PORT} is reachable on your LAN unless blocked by another firewall."
fi
