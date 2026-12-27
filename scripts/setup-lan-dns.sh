#!/usr/bin/env bash
# Configures the Raspberry Pi to resolve a custom .lan domain locally (e.g. kkhome.lan).
# Usage: sudo ./scripts/setup-lan-dns.sh [PI_IP] [DOMAIN]
set -euo pipefail

PI_IP="${1:-$(hostname -I | awk '{print $1}')}"
DOMAIN="${2:-kkhome.lan}"

echo "==> Mapping ${DOMAIN} -> ${PI_IP} in /etc/hosts (local Pi resolution)"
if grep -qE "[[:space:]]${DOMAIN}([[:space:]]|$)" /etc/hosts; then
  sed -i -E "s|^[^#]*[[:space:]]${DOMAIN}([[:space:]]|$)|${PI_IP} ${DOMAIN}\1|" /etc/hosts
else
  echo "${PI_IP} ${DOMAIN}" >> /etc/hosts
fi

echo "==> Done on the Pi."
echo ""
echo "To make http://${DOMAIN} work on other devices on your Wi-Fi:"
echo "  1. Router / Pi-hole / AdGuard Home (all phones, TVs, PCs):"
echo "       Add Local DNS record:  ${DOMAIN}  ->  ${PI_IP}"
echo "  2. Windows PC (instant, no router access):"
echo "       Run PowerShell as Administrator:"
echo "       Add-Content C:\\Windows\\System32\\drivers\\etc\\hosts \"\`n${PI_IP}   ${DOMAIN}\""
echo "  3. macOS / Linux:"
echo "       echo '${PI_IP} ${DOMAIN}' | sudo tee -a /etc/hosts"
echo ""
echo "Note: http://kkhome.local and http://${PI_IP}:8080 continue to work alongside http://${DOMAIN}."
