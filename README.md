# Pi NAS Server

Lightweight, hyperfast Rust (Axum + Tokio) HTTP file server packaged as a Docker container for Raspberry Pi. Any device on your LAN can browse, upload, and download files through a clean web UI or REST API while the Pi streams everything directly to your mounted **Seagate USB drive**.

## Architecture

```
pi-nas-server/
├── Cargo.toml
├── Dockerfile                # Multi-stage arm64/amd64 image (~20 MB binary)
├── docker-compose.yml        # Mounts Seagate USB drive -> /data, exposes :8080
├── .env.example              # Optional overrides (port, mount path, auth token)
├── scripts/
│   ├── setup-seagate.sh      # Inspect & mount the Seagate USB drive on the Pi
│   └── open-port.sh          # Allow TCP port through ufw if installed
├── src/
│   ├── main.rs               # Entrypoint, tracing, graceful shutdown
│   ├── lib.rs                # Library root for modular reuse & integration tests
│   ├── config.rs             # Env-based configuration with defaults
│   ├── error.rs              # Unified HTTP/JSON error mapping
│   ├── storage.rs            # Safe path resolution, atomic streaming I/O, disk usage
│   ├── routes/
│   │   ├── mod.rs            # Router builder + optional Bearer/query auth middleware
│   │   ├── health.rs         # GET /api/health, GET /api/storage
│   │   ├── files.rs          # List, multipart upload, raw PUT, download, mkdir, delete
│   │   └── ui.rs             # Embedded single-file web dashboard
│   └── web/
│       └── index.html        # Zero-dependency drag-and-drop web UI
└── tests/
    ├── unit.rs               # Unit tests (config math, path safety, temp file filtering)
    ├── functional.rs         # Functional tests (UI HTML, overwrite, empty multipart, error codes)
    ├── integration.rs        # End-to-end HTTP integration tests using a temp directory
    └── performance.rs        # Throughput (20 MB stream) & concurrency benchmarks
.github/
└── workflows/
    ├── ci.yml                # Format, clippy, full test suite, and Docker build check
    └── deploy.yml            # Self-hosted Pi runner: pull, rebuild, healthcheck, verify /data
```

### Why HTTP instead of FTP?
- Works directly from any phone, tablet, laptop browser, or `curl` on your LAN.
- Avoids FTP passive-mode port-range headaches behind Docker NAT.
- Streams uploads atomically straight to disk (`temp file -> rename`) so RAM stays tiny even for multi-GB files on a Pi.

---

## Quick Start on Raspberry Pi

### 1. Mount your Seagate USB drive
```bash
chmod +x scripts/*.sh
sudo ./scripts/setup-seagate.sh /mnt/seagate
```
Follow the printed instructions to mount `/dev/sdX1` (and optionally add its UUID to `/etc/fstab` so it auto-mounts after reboot).

### 2. Configure (optional)
```bash
cp .env.example .env
# Edit .env if your Seagate drive is mounted elsewhere or if you want AUTH_TOKEN / custom PORT
```

### 3. Build & start the Docker container
```bash
docker compose up --build -d
```

### 4. Open the port (if using `ufw`)
```bash
sudo ./scripts/open-port.sh 8080
```

### 5. Access from any device on your network
Open:
```
http://<RASPBERRY_PI_IP>:8080
```
(Find the Pi's IP with `hostname -I`.)

---

## API Reference

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/` | TV-friendly web dashboard (single Upload button, drag-and-drop overlay, built-in multi-file viewer) |
| `GET` | `/api/health` | Health check (always open for Docker healthcheck) |
| `GET` | `/api/storage` | Seagate drive total/used/available bytes |
| `GET` | `/api/files?path=sub` | List files and folders |
| `POST` | `/api/upload?path=sub` | Multipart streaming upload (`file` form fields) |
| `PUT` | `/api/files/*path` | Raw streaming upload (ideal for `curl -T`) |
| `GET` | `/api/download/*path` | Streaming download (supports `?inline=1` for viewers & HTTP `Range` seeking) |
| `POST` | `/api/mkdir` | Create folder (`{"path":"photos/2026"}`) |
| `DELETE` | `/api/files/*path` | Delete file or folder |

## Built-In Multi-File Viewer

Clicking any file opens it directly inside the responsive viewer modal with **Prev / Next** buttons and **`←` / `→` keyboard navigation**:
- **Images & Icons:** `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.svg`, `.bmp`, `.avif`, `.ico`
- **Video & Audio:** `.mp4`, `.webm`, `.mov`, `.m4v`, `.mp3`, `.wav`, `.flac`, `.ogg`, `.m4a`, `.aac` (with HTTP `Range` seeking)
- **PDF:** `.pdf` (inline frame + Open Tab button)
- **Spreadsheets:** `.csv`, `.tsv` (built-in table), `.xlsx`, `.xls`, `.ods` (lazy-loaded SheetJS with sheet tabs)
- **3D Models:** `.obj` (offline zero-dependency interactive wireframe canvas with drag-to-orbit & scroll-to-zoom)
- **Text / Data / Code:** `.json` (pretty-printed), `.md`, `.txt`, `.log`, `.yaml`, `.toml`, `.rs`, `.py`, `.js`, `.ts`, `.html`, `.css`, `.sh`, etc.
- **Fallback:** Metadata card with one-click Download button

### Example `curl` commands
```bash
# Stream upload a large file directly to Seagate/movies/
curl -T video.mkv http://<PI_IP>:8080/api/files/movies/video.mkv

# Multipart upload
curl -F "file=@photo.jpg" "http://<PI_IP>:8080/api/upload?path=photos"

# With AUTH_TOKEN enabled
curl -H "Authorization: Bearer <TOKEN>" http://<PI_IP>:8080/api/files
```

---

## Running the Test Suite

On any machine with Rust installed (or inside a Rust container on the Pi):
```bash
cargo test -- --nocapture
# or via Docker:
docker run --rm -v "$PWD":/app -w /app rust:slim-bookworm cargo test -- --nocapture
```
Test suites included:
- `tests/unit.rs` — config defaults/math, safe path resolution, traversal & null-byte rejection, `.pi-nas-part-*` filtering
- `tests/functional.rs` — dashboard HTML serving, file overwrite semantics, empty multipart rejection, directory-download & missing-delete handling
- `tests/integration.rs` — health, storage stats, `mkdir` → `PUT` → list → download → delete, multipart upload, path traversal blocking, upload size limit, optional Bearer/`?token=` auth
- `tests/performance.rs` — 20 MB streaming upload/download throughput & 50 concurrent `/api/health` requests

---

## Static IP, Boot Auto-Start & Local DNS

1. **Static IP (Router DHCP Reservation recommended):**
   Bind your Pi's MAC address (`ip link show`) to a fixed IP (e.g. `192.168.1.50`) in your router admin page.
2. **Auto-start Docker on boot:**
   ```bash
   sudo systemctl enable docker containerd
   ```
   `docker-compose.yml` uses `restart: unless-stopped` and `create_host_path: false` so it auto-starts on boot and refuses to silently fall back to the SD card if the drive is unplugged.
3. **Local domain names (all work simultaneously):**
   `docker-compose.yml` exposes both port `80` and port `8080`, so existing bookmarks and CI healthchecks keep working while clean URLs drop `:8080`:
   - `http://kkhome.lan` *(via LAN DNS below)*
   - `http://kkhome.local` and `http://kkhome.local:8080` *(via mDNS / Avahi — zero config)*
   - `http://<PI_IP>` and `http://<PI_IP>:8080`

   - **mDNS (`.local`):**
     ```bash
     sudo apt install -y avahi-daemon
     sudo hostnamectl set-hostname kkhome
     sudo sed -i 's/\bpi\b/kkhome/g' /etc/hosts
     sudo systemctl enable --now avahi-daemon
     sudo systemctl restart avahi-daemon
     ```
   - **Custom `.lan` domain (`http://kkhome.lan`):**
     - **Router DNS / Pi-hole / AdGuard Home (whole network):** add a Local DNS record `kkhome.lan` → `<PI_IP>` (e.g. `192.168.29.249`).
     - **Windows PC (instant, no router access):** append `192.168.29.249   kkhome.lan` to `C:\Windows\System32\drivers\etc\hosts` as Administrator.
     - **On the Pi itself:** add `192.168.29.249 kkhome.lan` to `/etc/hosts` (or run `sudo ./scripts/setup-lan-dns.sh 192.168.29.249 kkhome.lan`).

---

## CI/CD & Deployment Monitoring (GitHub Actions)

- `.github/workflows/ci.yml` — runs `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -- --nocapture`, and `docker build` on every push/PR to `main`.
- `.github/workflows/deploy.yml` — runs on a **self-hosted GitHub Actions runner on your Pi** (outbound connection only — no public IP or port forwarding needed). When CI passes on `main`, it pulls, rebuilds, restarts the container, verifies `/api/health`, and checks `df -h /data`.

---

## Future Enhancements Roadmap

Planned upgrades organized by area:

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
- [ ] **Clean Local URL (drop `:8080`)** — optional `caddy:alpine` reverse proxy service in `docker-compose.yml` listening on port `80`.
- [ ] **Native Network Drive (SMB)** — optional Samba sidecar container so Windows (`Z:\`) and macOS Finder can mount the Seagate drive directly alongside the web interface.

### Performance & Reliability
- [ ] **Resumable Chunked Uploads** — upload multi-GB files in 8–16 MB chunks so interrupted Wi-Fi transfers resume cleanly from the last completed chunk.
- [ ] **Pi & Drive Health Panel** — expose Seagate SMART health/temperature (`smartctl`), Pi CPU temperature, memory usage, and uptime inside the dashboard.
- [ ] **Automated Backups** — scheduled `rsync` or `rclone` backup job to a second USB drive or encrypted cloud storage.
- [ ] **Wired Gigabit & USB 3.0 Guide** — document expected throughput ceilings (Ethernet vs. Wi-Fi, USB 3.0 vs. USB 2.0, sequential vs. small files).

### Security & Remote Access
- [ ] **User Accounts & Permissions** — separate Admin (read/write/delete) and Guest (read-only) roles.
- [ ] **Expiring Share Links** — generate short-lived links (`/s/<token>`) for sharing a specific file or folder with optional PIN protection.
- [ ] **Private Remote Access (Tailscale)** — optional WireGuard mesh VPN setup to reach the NAS securely outside the home network without router port forwarding.
