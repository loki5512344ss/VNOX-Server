# LNEx Protocol

> **Phase 1:** JSON over plain TCP, raw Opus over UDP. Wire encryption is Phase 2.
> See [00-status.md](../00-status.md).

LNEx (Loki Network Exchange) is the networking protocol used by VNOX.

It is a custom application-layer protocol that runs over TCP and UDP.
It defines how VNOX clients and servers communicate — packet format,
encryption, routing, identity, and federation.

---

## Design goals

- low latency for voice packets (UDP path)
- reliable delivery for control messages (TCP path)
- encrypted by default in production (Phase 2 target; plaintext in v0.1.x dev builds)
- identity without central authority: keypair-based, no email, no server account registry
- federation between independent nodes (Phase 3)

## Non-goals

- backward compatibility with Discord, TeamSpeak, or Matrix
- browser / WebSocket native support (use a gateway adapter if needed)
- guaranteed ordering on the UDP voice path

---

## Version

Current version: `LNEx v4` (TCP runs inside TLS 1.3 and requires a Central account proof; see [tls.md](tls.md) and [central-account.md](central-account.md)). There is no negotiation with older versions.

Version is negotiated during handshake. Clients and servers advertise
their supported versions. If no common version exists, the connection
is rejected with `ERR_VERSION_MISMATCH`.

LNEx versioning is independent from VNOX client and server versioning.
A new VNOX release may or may not bump the LNEx version.

---

## Transport mapping

| Path | Transport | Used for |
|------|-----------|---------|
| Control | TCP | auth, chat, channels, events, federation |
| Voice | UDP | audio frames, realtime state |

Both paths use LNEx packet framing. The packet format is the same;
the transport-specific behavior (ordering, retransmit) is left to TCP/UDP.

---

## Connection lifecycle

```
Client                          Gateway
  │                                │
  │──── TCP connect ───────────────▶│
  │◀─── HELLO (server pubkey) ──────│
  │──── AUTH (client pubkey + sig) ─▶│
  │◀─── SESSION (session_id, token) ─│
  │                                │
  │   [control channel established] │
  │                                │
  │──── JOIN_CHANNEL ──────────────▶│
  │◀─── CHANNEL_STATE ──────────────│
  │                                │
  │   [UDP voice path]             │
  │──── UDP VOICE_PACKET ──────────▶│ Voice Node
  │◀─── UDP VOICE_PACKET ───────────│
```

Full state machine: see individual spec files.

---

## Protobuf linting

Use the Buf v2 policy in `protocol/buf.yaml`:

```sh
# From VNOX-Server/protocol:
buf lint --error-format=text
# From VNOX-Server (select the schema directory as the input):
buf lint protocol --error-format=text
# Optional file filters, relative to the current working directory:
buf lint protocol --path protocol/lnex.proto --path protocol/voice.proto
```

`buf lint --path protocol` alone from the repository root does **not** discover
the nested configuration: `--path` filters files but does not select the input
root. Likewise, `--config protocol/buf.yaml` alone does not change that root.
Buf LSP discovers the schema-local configuration for opened `.proto` files;
its diagnostics are separate from rust-analyzer's Rust diagnostics.

The established flat `lnex.proto` (`lnex`) and `voice.proto` (`lnex.voice`)
packages are retained for compatibility. Only those exact files are exempt from
`DIRECTORY_SAME_PACKAGE`, `PACKAGE_DIRECTORY_MATCH` and `PACKAGE_VERSION_SUFFIX`.
All other `STANDARD` rules, including `ENUM_VALUE_PREFIX`, remain enabled, and
new files receive no package/layout exemption. The unreleased Phase 1 error enum
uses `PHASE1_ERROR_CODE_*`: numeric values 0–11 and protobuf field tags are
unchanged; generated enum/string names change only for these new values.

---

## Sections

- [lnex-phase1.md](lnex-phase1.md) — additive v4 device public keys, durable to-device delivery and opaque data contract
- [lnex-phase1-verification.md](lnex-phase1-verification.md) — final-tree checks, executed coverage and explicit PostgreSQL/cancellation limits
- [packets.md](packets.md) — packet format, base and voice packets, Protobuf schema
- [voice-pipeline.md](voice-pipeline.md) — Opus codec, UDP relay, jitter buffer
- [federation/README.md](federation/README.md) — node discovery, cross-node routing
- [identity.md](identity.md) — keypair model, auth flow, permissions
- [security.md](security.md) — encryption, threat model
- [tls.md](tls.md) — TLS 1.3 control plane, trust model, LNEx v4 handshake
