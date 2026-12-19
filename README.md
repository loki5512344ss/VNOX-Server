# VNOX — Server

> Self-hosted voice and chat server. No cloud. No tracking. Your hardware, your rules.

**Not Discord. Not TeamSpeak. Not someone else's cloud.**

[![License: LGPL-3.0](https://img.shields.io/badge/license-LGPL--3.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://www.rust-lang.org/)
[![Status: Phase 1](https://img.shields.io/badge/status-phase%201%20%E2%80%94%20implemented-yellow.svg)](docs/00-status.md)

---

## What is VNOX?

VNOX is a self-hosted, real-time voice and text communication platform built entirely in Rust. It runs on your own server, uses a custom low-latency protocol (LNEx), and has no dependency on any third-party infrastructure.

The architecture is deliberately split into two components:

- **Gateway** — TCP server: authentication, channels, text chat, guilds, roles, permissions, DMs, invites, audit log
- **Voice Node** — UDP relay: Opus audio, jitter buffer, per-channel packet routing

Both are written in Rust on top of Tokio. The client is a separate native application at [`VNOX-Client/`](../VNOX-Client/).

---

## Why Rust?

- Tokio async runtime handles thousands of concurrent connections with minimal overhead
- No GC pauses during active voice sessions
- Memory safety without a garbage collector
- Single cross-platform binary — Windows, macOS, Linux

---

## Architecture

```
┌──────────────────────────────────────────────────────┐
│                    VNOX Client                       │
│              (Rust + Slint UI)                       │
└──────────────────────┬───────────────────────────────┘
                       │ LNEx v3
            ┌──────────┴──────────┐
            │ TCP                 │ UDP
            ▼                     ▼
┌─────────────────────┐   ┌──────────────────────┐
│      Gateway        │   │     Voice Node        │
│   (Rust / Tokio)    │   │      (Rust)           │
│                     │   │                        │
│  auth (Ed25519)     │   │  Opus relay           │
│  channels           │   │  jitter buffer        │
│  sessions           │   │  packet routing       │
│  guilds, roles      │   │  member tracking      │
│  permissions        │   └──────────────────────┘
│  DMs, invites       │
│  audit log          │
│  rate limiting      │
│  Prometheus metrics │
└──────────┬──────────┘
           │ SQLite
           ▼
      ┌──────────┐
      │ Storage  │
      └──────────┘
```

Full architecture details: [docs/01-architecture.md](docs/01-architecture.md)

---

## Features

### Implemented
- **Auth:** Ed25519 challenge-response, session tokens, reconnect with backoff
- **Encryption:** TLS 1.3 (rustls) on TCP with SPKI pinning, ChaCha20-Poly1305 on UDP voice
- **Channels:** Create, delete, list; text and voice channel types
- **Text chat:** Persistent history via SQLite, reactions, replies, edit, delete, typing indicators, read receipts
- **Direct Messages:** 1:1 DMs with persistent history, unread badges, search
- **Guilds:** Create, list, delete, settings
- **Roles:** u64 permission bits, channel overrides, owner bypass
- **Invites:** Permanent and temporary, accept/decline
- **Friends:** Requests, accept/decline, Online/All/Pending/Blocked tabs
- **Presence:** Online/Idle/DND/Invisible, custom status text, activity display
- **Rate limiting:** Per-session token bucket on chat + DMs
- **Metrics:** Prometheus (messages, DMs, voice packets, connections, auth failures, guilds, sessions)
- **Admin HTTP:** `GET /health`, `GET /version`, `GET /metrics`
- **Audit log:** All guild mutations logged
- **Identity vault:** Optional Argon2id + ChaCha20-Poly1305 keyfile encryption at rest
- **Keyfile export/import:** Encrypted or plain JSON keyfile with passphrase

### Planned
- PostgreSQL backend (Phase 2)
- Federation protocol (Phase 3)
- Plugin runtime (Phase 3)

---

## Status

Phase 1 is implemented. Not production ready.

| Component      | Status                                               |
|----------------|------------------------------------------------------|
| Gateway        | TCP listener, LNEx handshake, channels, chat, SQLite |
| Voice node     | UDP relay, voice packet routing, jitter buffer       |
| Desktop client | Slint UI, net layer, audio pipeline (partial)        |
| LNEx protocol  | v3: Protobuf over TLS 1.3                           |
| Encryption     | TLS 1.3 (TCP) + ChaCha20-Poly1305 (UDP voice) - DONE  |
| Federation     | Planned (Phase 3)                                    |
| Mobile client  | Planned (Phase 3)                                    |

See [docs/00-status.md](docs/00-status.md) for a full breakdown.

---

## Quick start

Download the Linux binary release for your architecture, verify the release-level
`SHA256SUMS` before extracting, then verify the archive's internal `SHA256SUMS`.
Releases contain `vnox-serverd`, `vnox-gateway`, `vnox-voice-node`, `vnox-hub`,
`config.example.toml`, both deployment trees and `LICENSE`.
Follow the [binary/systemd installation guide](deploy/server/README.md) for the
dedicated user, `/etc/vnox/config.toml`, `/var/lib/vnox-server`, TLS and backups.

For a foreground launch after preparing the config and writable data paths:

```bash
./vnox-serverd --config /absolute/path/config.toml
```

For development from source, use Rust 1.100+ (Nix pins 1.100.1):

```bash
# Run from VNOX-Server/
cargo run -p vnox-serverd -- --config dev/config.toml
```

The combined daemon connects gateway authorization to the voice relay through
an in-process bridge. Separate gateway and voice-node processes do not yet
exchange voice credentials; the standalone relay rejects voice traffic.

The example binds gateway TCP 7600, voice UDP 7700 and admin HTTP 7601 to
loopback. For remote clients adjust gateway/voice binds and firewall rules while
keeping `gateway.admin_bind = "127.0.0.1:7601"` explicit. Configure
`gateway.central_account` with your trusted Central issuer UUID/public key;
without it every client admission is rejected. Config reference: [dev/README.md](dev/README.md).

### Source guardrails

Run `bash scripts/check-structure.sh` for GitHub annotations and per-rule counts,
and `bash tests/check-structure.sh` for temporary-tree fixture tests. The guard
requires Bash 4+, Perl, find, sort and awk. It defaults to warnings with exit 0;
`VNOX_STRUCTURE_MODE=error` keeps warning annotations and exits 1 when violations exist.
`VNOX_MAX_FILE_LINES` defaults to 300 for `.rs` and `.slint` files, and
`VNOX_MAX_FILES_PER_DIR` defaults to 6 direct `.rs`, `.slint` and `.proto` files.

The guard also checks multiline inline `cfg(test)` modules in production Rust,
`allow` attributes without `reason =`, and TODO/FIXME lines without a link such
as `(TODO.md)` or `[entry](../TODO.md#entry)`. Hygiene checks scan source files
only, including tests; directories named `tests/` are exempt only from the inline
test module rule. External test module declarations require an explicit `#[path]`
attribute, placed before or after `#[cfg(test)]`. Structural
attribute checks ignore comments, character literals and string literals while
preserving Rust lifetimes. A filename such as `src/tests.rs` is still checked.
This is a text-based
guard, not a Rust parser; TODO/FIXME links must appear on the same line.
Directories named `target`, `migrations`, `assets`, `deploy`, `plugins` and `.git`
are excluded throughout the tree. Markdown documents and data files are not
scanned. CI runs `cargo clippy --workspace --all-targets --all-features -- -D warnings`
without lint suppression flags.

### Nix package

```bash
nix build --no-write-lock-file .#vnox-server
./result/bin/vnox-serverd --config /absolute/path/config.toml
```

The `vnox-server` flake package includes the daemon, gateway and voice node;
Central Hub is distributed separately in the release archive. Nix service setup
is described in the [installation guide](deploy/server/README.md#nix-alternative-and-foreground-launch).

### Build dependencies

Gateway builds require `protoc` (for example, `protobuf-compiler` on Ubuntu).
The voice relay forwards encoded packets and does not require libopus; the codec is a client dependency.

---

## Protocol: LNEx

LNEx is a custom application-layer protocol for low-latency federated communication. Sits above TCP and UDP, defines packet framing, encryption, and routing.

LNEx v3 uses Protobuf payloads over TLS 1.3 for the TCP control plane and
authenticated, encrypted UDP packets for voice.

The specification is **CC0** (public domain) — anyone can implement a compatible client or server.

Details: [docs/02-protocol/README.md](docs/02-protocol/README.md)

---

## Project structure

```
crates/
  ├── proto/       # Shared protobuf generation, LNEx types and framing
  ├── storage/     # SQLite/Postgres repositories and migrations
  ├── gateway/     # TCP/TLS, dispatch, handlers, domain and services
  ├── hub/         # HTTP accounts, auth, avatars and infrastructure
  ├── voice-node/  # UDP listener, relay and jitter buffers
  └── serverd/     # Unified daemon (gateway + voice)
protocol/         # Unchanged wire schemas, compiled by crates/proto/build.rs
docs/             # Documentation
dev/              # Local development config
scripts/          # Structure guard (300 lines/file, 4 source files/directory)
```

Each crate keeps its tests under `tests/`. Production modules may reference
private unit tests through `#[cfg(test)]` and `#[path]` declarations. Run
`bash scripts/check-structure.sh` to enforce the structure rules locally;
the default mode and CI both fail on violations.

---

## Links

- [Architecture](docs/01-architecture.md)
- [Protocol](docs/02-protocol/README.md)
- [Current status and limitations](docs/00-status.md)
- [Server setup](docs/03-server/deployment.md)
- [Local dev config](dev/README.md)
- [Contributing](docs/community/contributing.md)
- [Changelog](CHANGELOG.md)

---

## License

Server code: **LGPL-3.0-or-later** — see [LICENSE](LICENSE)  
LNEx protocol specification: **CC0** (public domain)
