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
    └── integration.rs        # End-to-end HTTP integration tests using a temp directory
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
| `GET` | `/` | Web dashboard (drag-and-drop upload, browse, download, delete, mkdir) |
| `GET` | `/api/health` | Health check (always open for Docker healthcheck) |
| `GET` | `/api/storage` | Seagate drive total/used/available bytes |
| `GET` | `/api/files?path=sub` | List files and folders |
| `POST` | `/api/upload?path=sub` | Multipart streaming upload (`file` form fields) |
| `PUT` | `/api/files/*path` | Raw streaming upload (ideal for `curl -T`) |
| `GET` | `/api/download/*path` | Streaming download |
| `POST` | `/api/mkdir` | Create folder (`{"path":"photos/2026"}`) |
| `DELETE` | `/api/files/*path` | Delete file or folder |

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
cargo test
```
The integration tests in `tests/integration.rs` spin up the real Axum router against an isolated temporary directory — no Seagate drive needed. They verify:
- Health & disk usage endpoints
- `mkdir` → `PUT` upload → list → download → delete round-trip
- Multipart form upload
- Path traversal protection (`../` and URL-encoded variants)
- Upload size limit enforcement (`413 Payload Too Large`)
- Optional Bearer & `?token=` auth middleware (with `/api/health` remaining open)
