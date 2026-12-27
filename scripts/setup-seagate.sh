#!/usr/bin/env bash
# Helper to locate and mount a Seagate USB drive on Raspberry Pi.
# Usage: sudo ./scripts/setup-seagate.sh [mountpoint]
set -euo pipefail

MOUNT_POINT="${1:-/mnt/seagate}"

echo "==> Connected block devices:"
lsblk -o NAME,SIZE,FSTYPE,LABEL,UUID,MOUNTPOINT

echo ""
echo "==> Creating mount point: ${MOUNT_POINT}"
mkdir -p "${MOUNT_POINT}"

echo ""
echo "Next steps:"
echo "  1. Find your Seagate partition above (e.g. /dev/sda1) and copy its UUID and FSTYPE."
echo "  2. Mount it now:"
echo "       sudo mount /dev/sda1 ${MOUNT_POINT}"
echo "  3. (Optional) Auto-mount on every reboot by adding a line to /etc/fstab:"
echo "     - For ext4:"
echo "         UUID=<YOUR-UUID> ${MOUNT_POINT} ext4 defaults,noatime,nofail 0 2"
echo "     - For exfat:"
echo "         UUID=<YOUR-UUID> ${MOUNT_POINT} exfat defaults,noatime,nofail,uid=1000,gid=1000,umask=000 0 0"
echo "     - For ntfs (requires ntfs-3g):"
echo "         UUID=<YOUR-UUID> ${MOUNT_POINT} ntfs-3g defaults,noatime,nofail,uid=1000,gid=1000,umask=000 0 0"
echo "  4. Test fstab without rebooting:"
echo "       sudo mount -a && df -h ${MOUNT_POINT}"
