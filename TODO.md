# Vnox Merge Plan (Server)

Source of truth: `../design/MERGE_PLAN.md`

## Goal

Vnox server as backend for merged Vnox+LockNet product: gateway + voice node
with to-device delivery, device list, opaque blob storage for E2EE.

## Decisions

1. License: LGPL-3.0-or-later
2. Transport: update LNEx (extend packets, keep TCP/UDP)
3. Storage: SQLite/Postgres, opaque ciphertext blobs
4. Voice: keep voice node (ChaCha20Poly1305 c2s/s2c)

## Phases

- [ ] Phase 1: to-device + device list + opaque blob storage + tables
- [ ] Phase 2: server endpoints for key sharing / cross-signing / backup
- [ ] Phase 3: profiles, guilds, permissions enforcement
- [ ] Phase 4: optional SFrame for voice

## Checks

- cargo fmt --check (max_width 100, edition 2024)
- cargo clippy --all-targets -- -D warnings
- cargo test --workspace
- max 350 lines per file (custom check)