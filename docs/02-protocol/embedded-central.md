# LNEx v4 additive: embedded Central (self-hosted admission)

Status: draft contract, implements the design in `../design/embedded-central.md`.
Additive to LNEx v4; no version bump. External-Hub admission is unchanged and stays
the default.

## 1. Mode negotiation

Add protobuf `bool embedded_central = 10` to `Session` and
`bool embedded_central = 5` to `ClientFeatures` (0x0232). The gateway advertises
true only when `[central] mode = "embedded"` and the local issuer key exists.
An `external`-mode gateway omits tag10, so clients fall back to the external
proof flow; an old client ignores tag5. No unsolicited packets.

## 2. Local issuer and account proof

In embedded mode the gateway generates `<data_dir>/central/issuer.json`
(Ed25519 keypair, private key file 0600) on first start. The issuer UUID and
public key are exposed read-only via the admin HTTP API (`GET /v1/central/issuer`)
and printed at startup.

The admission proof format is identical to
[central-account.md](central-account.md): UTF-8 JSON `{ "claims", "signature" }`,
claims signed with domain `VNOX-CENTRAL-ACCOUNT-v1\0`, audience `vnox-gateway`,
lifetime ≤ 600 s, `subject` = account UUID, `public_key` = the AUTH client key.
The only difference: the signature is made by the **local issuer**, and the
gateway trusts exactly that one issuer (its own), never a client-supplied key.

## 3. Invite-based enrollment (replaces browser device authorization)

In embedded mode a client obtains an account + device binding with a one-time
invite code instead of the Hub browser flow:

| Step | Actor | Action |
|---|---|---|
| 1 | admin | creates invite via admin HTTP `POST /v1/central/invites` → 32-char code (shown once, stored as SHA-256) |
| 2 | client | sends `InviteBind` (new packet 0x0260) with code + its Ed25519 public key |
| 3 | gateway | verifies code (single-use, TTL 600 s), creates account (handle from invite or chosen later) + device row, returns `InviteResult` (0x0261) with account UUID and a fresh signed proof |
| 4 | client | proceeds with normal HELLO/AUTH embedding the proof |

`InviteBind`/`InviteResult` payloads are protobuf in `lnex.proto`; client-sent
`InviteResult` is invalid (generic `InvalidPacket`). Codes are single-use:
concurrent binds for one code yield exactly one success. Failed binds are
rate-limited per connection (token bucket, 5/s burst 10) and audited.

The first account created on a fresh embedded node (or the account named by the
bootstrap token in config) is automatically added to `node_admin` — the
embedded equivalent of `admin_account_ids`.

## 4. Admin HTTP API (embedded mode only)

Served on `admin_bind` (loopback by default), authenticated by a bearer token
from config (`[central] admin_token`, 32 random bytes, stored hashed):

- `GET /v1/central/issuer` — issuer UUID + public key.
- `POST /v1/central/invites` — create invite `{handle?, ttl?}` → `{code}`.
- `GET /v1/central/accounts` — list accounts (id, handle, devices, created_at).
- `POST /v1/central/accounts/{id}/revoke` — revoke all devices of an account;
  existing proofs expire within 600 s.
- `POST /v1/central/accounts/{id}/admin` — grant/revoke `node_admin`.

All mutations are written to the audit log. Bodies bounded (≤ 4 KiB), responses
`no-store`. Without a configured `admin_token` these routes return 404.

## 5. Profiles

`PUT /v1/account/profile`-equivalent is served by the gateway admin API in
embedded mode (handle selection, display name) and by Hub in external mode;
the client picks by the `embedded_central` capability. Avatars reuse the Hub
pipeline (re-encode 256x256 PNG into SQLite).

## 6. Safety rules

- Mode is stored in the DB at first start; changing `[central] mode` afterwards
  is a startup error, not a silent switch.
- Issuer private key never leaves the process; only signatures are emitted.
- All admin mutations require the bearer token; audit log entries include
  actor, target and timestamp.
- Invite codes and admin token are stored only as SHA-256 hashes.
