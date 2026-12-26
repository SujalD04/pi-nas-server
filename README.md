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
3. **Local domain name:**
   - **Zero-config `.local`:**
     ```bash
     sudo apt install -y avahi-daemon
     sudo systemctl enable --now avahi-daemon
     sudo hostnamectl set-hostname pinas
     ```
     Access at `http://pinas.local:8080`.
   - **Custom domain (e.g. `http://nas.lan`):** point `nas.lan` → Pi static IP in your router DNS or Pi-hole / AdGuard Home, and optionally add a Caddy reverse proxy on port `80`.

---

## CI/CD & Deployment Monitoring (GitHub Actions)

- `.github/workflows/ci.yml` — runs `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -- --nocapture`, and `docker build` on every push/PR to `main`.
- `.github/workflows/deploy.yml` — runs on a **self-hosted GitHub Actions runner on your Pi** (outbound connection only — no public IP or port forwarding needed). When CI passes on `main`, it pulls, rebuilds, restarts the container, verifies `/api/health`, and checks `df -h /data`.
