# Configuration

All configuration lives in a single `config.toml` file.
Path: `/etc/vnox/config.toml` (or passed via `--config`).

For local development, see [dev/README.md](../../dev/README.md) and `dev/config.toml`.

Environment variables prefixed with `VNOX_` override any config file value.
Example: `VNOX_NODE_NAME=my-node` overrides `[node] name`.

---

## Full reference

```toml
# ─── NODE ──────────────────────────────────────────────────────────────────

[node]
# Human-readable name shown to connecting clients.
name = "my-node"

# Public address of this node. Used by federation and relay routing.
# Can be domain name or IP address.
address = "my-node.example.com"

# ─── GATEWAY ───────────────────────────────────────────────────────────────

[gateway]
# Address and port to listen for TCP client connections.
bind = "0.0.0.0:7600"

# Maximum concurrent client connections.
max_connections = 1000

# Idle session timeout in seconds. Sessions older than this
# without activity are terminated.
session_timeout = 300

# ─── VOICE ─────────────────────────────────────────────────────────────────

[voice]
# Address and port to listen for UDP voice packets.
bind = "0.0.0.0:7700"

# ─── STORAGE ───────────────────────────────────────────────────────────────

[storage]
# Directory for persistent data (message history, user records, etc.)
data_dir = "/var/lib/vnox"

# Database backend.
# Options: sqlite (default), postgres
backend = "sqlite"

# SQLite database path (used if backend = "sqlite")
sqlite_path = "/var/lib/vnox/vnox.db"

# PostgreSQL connection string (used if backend = "postgres")
# postgres_url = "postgresql://user:pass@localhost/vnox"

# ─── FEDERATION ────────────────────────────────────────────────────────────

[federation]
# Enable federation with other nodes.
# Phase 3 feature — disabled by default.
enabled = false

# Static list of trusted nodes to connect to on startup.
# bootstrap = [
#   "relay.other-node.example.com",
#   "192.168.1.20:7700",
# ]

```

---

## Environment variable overrides

Any config key can be overridden with an env var using the pattern:
`VNOX_` + section + `_` + key, uppercased, dots replaced with `_`.

Examples:

```bash
VNOX_NODE_NAME=my-node
VNOX_GATEWAY_BIND=0.0.0.0:7600
VNOX_LOGGING_LEVEL=debug
VNOX_STORAGE_BACKEND=postgres
VNOX_STORAGE_POSTGRES_URL=postgresql://user:pass@db/vnox
```

---

## Validating config

```bash
vnox-gateway --config /etc/vnox/config.toml --check
```

Exits 0 if config is valid, prints errors otherwise.

## Mandatory Central account admission (LNEx v4)

Every gateway connection needs a short-lived Central account proof, signed by the
explicitly configured issuer and bound to the client Ed25519 identity. Private mode
uses the same requirement. There is no anonymous admission switch. Configure the
public issuer identity obtained through your trusted Central operator:

```toml
[gateway.central_account]
issuer = "<Central issuer UUID>"
public_key = "<64-character Ed25519 public key hex>"
```

Missing or invalid trust rejects all account admissions. The gateway never accepts
a trust key from a client and never automatically discovers issuer keys over HTTP.
Central device logout/revocation prevents further proof refresh; previously issued
proofs remain valid for at most ten minutes. Active session lifetime follows the
existing gateway session policy. See [proof format](../02-protocol/central-account.md).
