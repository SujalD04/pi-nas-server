#!/usr/bin/env bash
# Opens the HTTP ports on the Raspberry Pi firewall (ufw), if ufw is installed and active.
# Usage: sudo ./scripts/open-port.sh [port...]   (defaults to: 80 8080)
set -euo pipefail

if [ "$#" -gt 0 ]; then
  PORTS=("$@")
else
  PORTS=(80 8080)
fi

if command -v ufw >/dev/null 2>&1; then
  for PORT in "${PORTS[@]}"; do
    echo "==> Allowing TCP port ${PORT} through ufw..."
    ufw allow "${PORT}/tcp" comment "pi-nas-server"
  done
  ufw status numbered
else
  echo "ufw is not installed. Ports ${PORTS[*]} are reachable on your LAN unless blocked by another firewall."
fi
