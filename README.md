# Pi NAS Server

Lightweight, hyperfast Rust (Axum + Tokio) HTTP file server packaged as a Docker container for Raspberry Pi. Any device on your local network can browse, preview, upload, and download files through a matte-graphite TV-friendly web interface or REST API while the Pi streams everything directly to your mounted **Seagate One Touch USB drive**.

## Architecture

```
pi-nas-server/
├── Cargo.toml
├── Dockerfile                # Multi-stage rust:slim-bookworm -> debian:bookworm-slim
├── docker-compose.yml        # Safe bind mount -> /data, exposes ports 80 and 8080
├── .env.example              # Template env overrides (mount path, ports, auth token)
├── .env.local                # Local Pi reference overrides (git-ignored)
├── scripts/
│   ├── setup-seagate.sh      # Inspect & permanently mount the Seagate USB drive
│   ├── open-port.sh          # Allow TCP ports 80 and 8080 through ufw if installed
│   └── setup-lan-dns.sh      # Map kkhome.lan -> Pi IP locally & show device setup
├── src/
│   ├── main.rs               # Entrypoint, tracing, graceful shutdown (SIGINT/SIGTERM)
│   ├── lib.rs                # Library root for modular reuse & tests
│   ├── config.rs             # Env-based configuration with defaults & validation
│   ├── error.rs              # Unified HTTP/JSON error mapping
│   ├── storage.rs            # Safe path resolution, atomic streaming I/O, disk usage
│   ├── routes/
│   │   ├── mod.rs            # Router builder + optional Bearer/?token= auth middleware
│   │   ├── health.rs         # GET /api/health, GET /api/storage
│   │   ├── files.rs          # List, multipart, raw PUT, ?inline=1 + HTTP Range download (256 KB buffer), mkdir, delete
│   │   └── ui.rs             # Serves embedded single-file web dashboard
│   └── web/
│       └── index.html        # Zero-dependency matte-graphite UI & multi-file viewer
├── tests/
│   ├── unit.rs               # Config math, path safety, temp file filtering
│   ├── functional.rs         # Dashboard HTML assertions, overwrite, empty multipart, errors
│   ├── integration.rs        # Full HTTP round-trip, auth, size limits, inline & Range seeking
│   └── performance.rs        # 20 MB stream throughput & 50 concurrent /api/health benchmark
└── .github/
    └── workflows/
        ├── ci.yml            # cargo fmt, clippy, full test suite, and Docker build
        └── deploy.yml        # Self-hosted ARM64 Pi runner: pull, rebuild, healthcheck, verify /data
```

### Why HTTP instead of FTP?
- Works directly from any phone, tablet, laptop browser, TV, or `curl` on your LAN.
- Avoids FTP passive-mode port-range headaches behind Docker NAT.
- Streams uploads atomically straight to disk (`.pi-nas-part-<uuid>` → rename on the same drive) so RAM stays low even for multi-GB files on a Pi.

---

## Raspberry Pi Prerequisites (Fresh OS)

Rust, Cargo, and Apache are **not** needed on the Pi host — Docker handles the build.

```bash
sudo apt update && sudo apt upgrade -y
sudo apt install -y git curl ca-certificates exfatprogs ntfs-3g ufw avahi-daemon
curl -fsSL https://get.docker.com | sh
sudo usermod -aG docker $USER
```
*(Log out and back in or reboot so `docker` runs without `sudo`.)*

---

## Quick Start on Raspberry Pi

### 1. Permanently mount your Seagate One Touch drive
Desktop auto-mounts under `/media/pi/` happen *after* Docker starts on boot, which can cause Docker to accidentally bind an empty SD-card folder. Mount permanently via UUID in `/etc/fstab`:

```bash
chmod +x scripts/*.sh
sudo ./scripts/setup-seagate.sh /mnt/seagate
```

For an `exfat` drive, add a line like this to `/etc/fstab` (`nofail` lets the Pi still boot if unplugged):
```
UUID=<YOUR-UUID> /mnt/seagate exfat defaults,noatime,nofail,uid=1000,gid=1000,umask=000 0 0
```
Then apply and verify:
```bash
sudo systemctl daemon-reload && sudo mount -a
df -h /mnt/seagate
```

### 2. Configure (optional)
```bash
cp .env.example .env
# Edit .env if your mount path, ports, MAX_UPLOAD_MB, or AUTH_TOKEN differ.
```
`docker-compose.yml` uses `create_host_path: false` on the bind mount so Docker refuses to silently fall back to the SD card if the drive is unplugged.

### 3. Build, start & enable on boot
```bash
sudo systemctl enable docker containerd
docker compose up --build -d
docker exec pi-nas-server df -h /data
```

### 4. Open firewall ports (only if `ufw` is active)
```bash
sudo ./scripts/open-port.sh        # allows 80/tcp and 8080/tcp
```

### 5. Access from any device on your network
All URLs work simultaneously (port `80` gives clean URLs; port `8080` stays open for compatibility and CI):
- `http://kkhome.lan` *(requires LAN DNS step below)*
- `http://kkhome.local` and `http://kkhome.local:8080` *(mDNS / Avahi)*
- `http://<PI_IP>` and `http://<PI_IP>:8080` *(e.g. `http://192.168.29.249`)*

---

## Dashboard UI & Built-In Multi-File Viewer

- **Matte-graphite hardware palette** (neutral dark default + cool-stone light toggle saved in `localStorage`).
- **Two-zone open layout:** flat masthead with integrated Seagate capacity bar flowing directly onto a hairline-separated file shelf (list and grid views).
- **TV-friendly responsive scale:** fluid typography (`clamp(15px, 0.45vw + 12px, 20px)` up to `1480px` width) with strong `:focus-visible` outlines for TV remotes and keyboards.
- **Single upload action:** one `Upload` button in the header plus a full-window drag-and-drop overlay and live transfer progress bar (percentage, bytes, speed, cancel) shown only during active uploads.
- **Sentence-case copy & safe DOM rendering:** active-voice labels throughout; modal/viewer filenames rendered via `textContent`.

Clicking any file opens the **in-app multi-file viewer** with **Previous / Next** buttons and **`ArrowLeft` / `ArrowRight`** keyboard navigation (`Escape` to close):
- **Images & Icons:** `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.svg`, `.bmp`, `.avif`, `.ico`
- **Video & Audio:** `.mp4`, `.webm`, `.mov`, `.m4v`, `.ogv`, `.mp3`, `.wav`, `.flac`, `.ogg`, `.m4a`, `.aac`, `.opus` (with HTTP `Range` seeking)
- **PDF:** `.pdf` (inline frame + Open in tab)
- **Spreadsheets:** `.csv`, `.tsv` (built-in table), `.xlsx`, `.xls`, `.ods` (lazy-loaded SheetJS with sheet tabs)
- **3D Models:** `.obj` (offline zero-dependency interactive wireframe canvas with drag-to-rotate & scroll-to-zoom)
- **Text / Data / Code:** `.json` (pretty-printed), `.md`, `.txt`, `.log`, `.yaml`, `.toml`, `.rs`, `.py`, `.js`, `.ts`, `.html`, `.css`, `.sh`, `.sql`, etc.
- **Fallback:** Clean info panel with Download button

---

## API Reference

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/` | Embedded web dashboard & multi-file viewer |
| `GET` | `/api/health` | Health check (always open for Docker healthcheck) |
| `GET` | `/api/storage` | Seagate drive total/used/available bytes |
| `GET` | `/api/files?path=sub` | List files and folders |
| `POST` | `/api/upload?path=sub` | Multipart streaming upload (`file` form fields) |
| `PUT` | `/api/files/*path` | Raw streaming upload (ideal for `curl -T`) |
| `GET` | `/api/download/*path` | Streaming download (`256 KB` buffer; supports `?inline=1` & HTTP `Range`) |
| `POST` | `/api/mkdir` | Create folder (`{"path":"photos/2026"}`) |
| `DELETE` | `/api/files/*path` | Delete file or folder |

### Example `curl` commands
```bash
# Stream upload a large file directly to Seagate/movies/
curl -T video.mkv http://kkhome.local/api/files/movies/video.mkv

# Multipart upload
curl -F "file=@photo.jpg" "http://kkhome.local/api/upload?path=photos"

# Fetch first 1 MB of a video with HTTP Range
curl -r 0-1048575 http://kkhome.local/api/download/movies/video.mkv -o chunk.bin

# With AUTH_TOKEN enabled
curl -H "Authorization: Bearer <TOKEN>" http://kkhome.local/api/files
```

---

## Running the Test Suite

On a machine with Rust installed, or via Docker on the Pi (using a cached Cargo registry volume):
```bash
cargo test -- --nocapture

# Via Docker on Raspberry Pi:
docker run --rm \
  -v "$PWD":/app \
  -v pi-nas-cargo-cache:/usr/local/cargo/registry \
  -w /app \
  rust:slim-bookworm \
  cargo test -- --nocapture
```

Test suites included (**17 tests total**):
- `tests/unit.rs` — config defaults/math, safe path resolution, traversal & null-byte rejection, `.pi-nas-part-*` filtering
- `tests/functional.rs` — dashboard HTML assertions (single `Upload` button, no duplicate dropzone, `inline=1`, `mountObjViewer`), file overwrite, empty multipart rejection, directory download & missing delete handling
- `tests/integration.rs` — health, storage stats, `mkdir` → `PUT` → list → download → delete, multipart upload, path traversal blocking, upload size limit, optional Bearer/`?token=` auth, `?inline=1`, HTTP `Range` (`206`) and out-of-bounds (`416`)
- `tests/performance.rs` — 20 MB streaming upload/download throughput & 50 concurrent `/api/health` requests

Sample Raspberry Pi benchmark *(unoptimized debug build, prior to the `256 KB` download buffer bump)*:
- `50` concurrent `/api/health` requests: `15.46 ms`
- `20 MB` upload: `405.87 MB/s` (`49.3 ms`)
- `20 MB` download: `44.83 MB/s` (`446.1 ms`)

---

## Static IP & Local Domain Names

### 1. Static IP
- **Preferred (with router admin):** create a DHCP Reservation binding the Pi's MAC address (`ip link show`) to a fixed IP.
- **Without router admin (`nmcli` on Pi OS Bookworm):** pick a free high IP (e.g. `192.168.29.249`), verify with `ping`, then set it manually:
  ```bash
  nmcli connection show --active
  sudo nmcli connection modify "<CONNECTION>" \
    ipv4.method manual \
    ipv4.addresses 192.168.29.249/24 \
    ipv4.gateway 192.168.29.1 \
    ipv4.dns "1.1.1.1 8.8.8.8"
  sudo nmcli connection up "<CONNECTION>"
  ```
  *(Note: Windows `arp -a` always prints `dynamic` for ARP-learned entries — check `nmcli -f ipv4.method` on the Pi to confirm `manual`.)*

### 2. Local domains (`kkhome.local` and `kkhome.lan`)
- **mDNS (`.local`):**
  ```bash
  sudo apt install -y avahi-daemon
  sudo hostnamectl set-hostname kkhome
  sudo sed -i 's/\bpi\b/kkhome/g' /etc/hosts
  sudo systemctl enable --now avahi-daemon
  sudo systemctl restart avahi-daemon
  ```
- **Custom `.lan` domain (`http://kkhome.lan`):**
  - **All devices (phones, TVs, PCs):** add a Local DNS record `kkhome.lan → 192.168.29.249` on your router or in Pi-hole / AdGuard Home.
  - **Windows PC (instant, no router access):** run PowerShell as Administrator:
    ```powershell
    Add-Content C:\Windows\System32\drivers\etc\hosts "`n192.168.29.249   kkhome.lan"
    ipconfig /flushdns
    ```
  - **On the Pi itself:** `sudo ./scripts/setup-lan-dns.sh 192.168.29.249 kkhome.lan`
  - **Domain tip:** stick to `.home.arpa` (RFC 8375), `.lan`, or `.home` rather than unowned public TLDs like `.net` to avoid DNS-over-HTTPS bypass and public collisions.

---

## Transfer Speed Guide

Transfer throughput is always limited by the slowest link in the chain:

```
Client Device ↔ Wi-Fi / Router ↔ Pi Network ↔ USB Port ↔ Seagate HDD ↔ Rust Server
```

| Link | Typical Real-World Speed |
|------|--------------------------|
| 2.4 GHz Wi-Fi | ~5–10 MB/s |
| 5 GHz Wi-Fi | ~20–45 MB/s *(halved if both client & Pi use Wi-Fi)* |
| Gigabit Ethernet | ~100–115 MB/s |
| USB 2.0 (black port) | ~30–35 MB/s ceiling |
| USB 3.0 (blue port) + HDD | ~80–130 MB/s sequential |
| Rust server (`pi-nas-server`) | 400+ MB/s *(never the bottleneck)* |

For best speed: wire the **Pi to Ethernet**, plug the Seagate drive into a **blue USB 3.0 port** (Pi 4/5), and avoid simultaneous heavy writes from multiple devices to the spinning HDD.

---

## CI/CD & Deployment Monitoring (GitHub Actions)

- `.github/workflows/ci.yml` — runs on GitHub cloud runners on every push/PR to `main`: `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -- --nocapture`, and `docker build`.
- `.github/workflows/deploy.yml` — runs on a **self-hosted ARM64 runner on the Pi** (outbound connection only — no port forwarding or public IP needed). When CI passes on `main`, it pulls `--ff-only`, runs `docker compose up --build -d`, verifies `/api/health` on **both ports `80` and `8080`**, and checks `docker exec pi-nas-server df -h /data`.

### One-time runner setup (in `~/actions-runner`, separate from the repo)
1. **GitHub → Settings → Actions → Runners → New self-hosted runner** → select **Linux** + **ARM64**.
2. Run the download, extract, and `./config.sh` commands inside `~/actions-runner` (if `curl` stalls on IPv6, add `-4`).
3. Install as a boot service:
   ```bash
   sudo ./svc.sh install
   sudo ./svc.sh start
   sudo ./svc.sh status
   ```
4. If GitHub ever reports the registration was deleted (e.g. removed from Settings or offline >30 days), remove the old runner in GitHub Settings, run `sudo ./svc.sh uninstall && rm -f .runner .credentials .credentials_rsaparams`, re-run `./config.sh` with a fresh token, and reinstall the service.

---

## Future Enhancements Roadmap

### Everyday File Management
- [ ] **Rename & Move** — rename files/folders in place and move items between folders without re-uploading.
- [ ] **Multi-Select Bulk Actions** — checkboxes for bulk delete, bulk move, and bulk download.
- [ ] **Trash / Soft Delete** — move deleted items to `.pi-nas-trash/` with configurable retention (e.g. 30 days) and one-click restore.
- [ ] **Download Folder as ZIP** — stream-compress folders on the fly (using `async_zip`) with zero temporary archive written to disk.
- [ ] **Global Search** — lightweight in-memory or SQLite filename index across all subfolders instead of filtering only the active folder.

### Media, Viewer & TV Experience
- [ ] **Image Thumbnails in Grid View** — generate and cache resized WebP/JPEG thumbnails so large photo folders load quickly on phones and TVs.
- [ ] **Auto-Play Next & Slideshow Mode** — automatically advance to the next video/audio track when playback ends, plus timed photo slideshow and fullscreen mode.
- [ ] **100% Offline Viewer Libraries** — vendor `xlsx.full.min.js` (and optionally `mammoth.js` for `.docx`) under `src/web/vendor/` so Office previews work without internet access.
- [ ] **Expanded Format Viewers** — `.docx` (Mammoth.js), `.stl`/`.glb` 3D models (Three.js), `.zip` archive browsing (JSZip), `.sqlite` inspection (sql.js), Markdown rendering (Marked.js), and code syntax highlighting (Highlight.js).
- [ ] **Native Network Drive (SMB)** — optional Samba sidecar container so Windows (`Z:\`) and macOS Finder can mount the Seagate drive directly alongside the web interface.

### Performance & Reliability
- [ ] **Resumable Chunked Uploads** — upload multi-GB files in 8–16 MB chunks so interrupted Wi-Fi transfers resume cleanly from the last completed chunk.
- [ ] **Pi & Drive Health Panel** — expose Seagate SMART health/temperature (`smartctl`), Pi CPU temperature, memory usage, and uptime inside the dashboard.
- [ ] **Automated Backups** — scheduled `rsync` or `rclone` backup job to a second USB drive or encrypted cloud storage.

### Security & Remote Access
- [ ] **User Accounts & Permissions** — separate Admin (read/write/delete) and Guest (read-only) roles.
- [ ] **Expiring Share Links** — generate short-lived links (`/s/<token>`) for sharing a specific file or folder with optional PIN protection.
- [ ] **Private Remote Access (Tailscale)** — optional WireGuard mesh VPN setup to reach the NAS securely outside the home network without router port forwarding.
