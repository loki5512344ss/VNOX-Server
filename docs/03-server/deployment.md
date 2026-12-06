# Deployment

The supported community deployment is the **`vnox-serverd` binary**, optionally
managed by systemd. It runs gateway and voice together with the in-process
authorization bridge. Separate `vnox-gateway` and `vnox-voice-node` processes do
not exchange voice credentials yet; the standalone relay rejects voice traffic.

Follow the [step-by-step binary/systemd installation](../../deploy/server/README.md)
for download and SHA256 verification, service account creation, configuration,
TLS, firewall, activation, upgrades and consistent backups. The release archive
contains all four binaries (`vnox-serverd`, `vnox-gateway`, `vnox-voice-node`,
`vnox-hub`), `config.example.toml`, `deploy/server/`, `deploy/central/`, `LICENSE`,
`README.md` and internal `SHA256SUMS`. The release-level `SHA256SUMS` verifies
the archives before extraction. The Hub has its own
[Central deployment guide](../../deploy/central/README.md).

## Paths and network

| Setting | Distributed example | Community service installation |
|---|---|---|
| Config | `dev/config.toml` / `config.example.toml` | `/etc/vnox/config.toml` |
| `storage.data_dir` | `./dev/data` | `/var/lib/vnox-server` |
| `storage.sqlite_path` | `./dev/data/vnox.db` | `/var/lib/vnox-server/vnox.db` |
| `gateway.bind` | `127.0.0.1:7600` (TCP TLS) | reachable interface, e.g. `0.0.0.0:7600` |
| `voice.bind` | `127.0.0.1:7700` (UDP) | reachable interface, e.g. `0.0.0.0:7700` |
| `gateway.admin_bind` | `127.0.0.1:7601` (HTTP) | explicitly keep `127.0.0.1:7601` |

Use absolute storage paths with the unit's strict filesystem sandbox. Its
dedicated `vnox-server` account can persist writes only in `/var/lib/vnox-server`.
Open TCP 7600 and UDP 7700 in host/provider firewalls and forward them through
NAT if needed. Set `node.address` to the address clients can reach. Do not expose
admin HTTP; omitting `admin_bind` defaults to all interfaces on TCP 7601.

Configure `[gateway.central_account]` with the issuer UUID and Ed25519 public
key supplied by a trusted Central operator. Missing trust rejects every client
admission, even with healthy listeners. A directory listing does not establish
issuer trust. Clients need valid Central account/device proofs.

TLS 1.3 is mandatory. The default self-signed certificate is backed by
`server_identity.json` in the data directory; publish `tls/fingerprint.txt` over a
trusted channel. For CA certificates configure both `gateway.tls_cert_path` and
`gateway.tls_key_path`, readable by the service account in protected `/etc/vnox/tls`
paths. See the installation guide for modes and renewal. TCP proxies must pass
TLS through; this listener cannot use an HTTP reverse proxy's TLS termination.

## Foreground and Nix alternatives

After adjusting a copy of the example config:

```sh
./vnox-serverd --config /absolute/path/config.toml
```

The daemon accepts `--config` (default `/etc/vnox/config.toml`); it currently has
no `--help`, `--version` or `--check` mode. For development see
[dev/README.md](../../dev/README.md).

From a source checkout:

```sh
nix build --no-write-lock-file .#vnox-server
./result/bin/vnox-serverd --config /absolute/path/config.toml
```

The `vnox-server` flake package contains serverd, gateway and voice-node, excluding
Hub. For NixOS service integration use a declarative unit referencing the store
binary and the same paths/hardening; the supplied unit uses `/usr/local/bin`.

## First connection test

```sh
sudo systemctl status vnox-serverd
curl --fail http://127.0.0.1:7601/health
sudo journalctl -u vnox-serverd -f
```

Connect an authenticated client from another host, verify the TLS fingerprint or
CA trust, then test chat and voice. Admin health alone does not validate client
admission, TLS trust or voice. See [operations](operations.md) for logs and backups.
