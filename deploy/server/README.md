# Community server: binary and systemd installation

Run `vnox-serverd` for a community server: it bundles the TCP gateway and UDP
voice relay with their in-process authorization bridge. Separate `vnox-gateway`
and `vnox-voice-node` processes do not exchange voice credentials yet; the
standalone relay rejects voice traffic. `vnox-hub` is the separate Central
service; see [Central deployment](../central/README.md).

## 1. Download and verify a release

On a Linux system with systemd, download the archive for the host architecture
and the release-level `SHA256SUMS` from the project's release page. Set
`RELEASE_URL` to that release's download base URL and `VERSION` to its version
without the `v` prefix. For x86-64:

```sh
set -eu
VERSION=0.1.0  # replace with the selected release
TARGET=x86_64-unknown-linux-gnu  # or aarch64-unknown-linux-gnu
RELEASE_URL=https://github.com/OWNER/REPOSITORY/releases/download/v${VERSION}
NAME=vnox-server-${VERSION}-${TARGET}
mkdir -p vnox-install
cd vnox-install
curl --fail --location --output "$NAME.tar.gz" "$RELEASE_URL/$NAME.tar.gz"
curl --fail --location --output SHA256SUMS "$RELEASE_URL/SHA256SUMS"
# The release manifest includes other architectures; verify only this archive.
awk -v archive="./$NAME.tar.gz" '$2 == archive { print }' SHA256SUMS > selected.SHA256SUMS
test "$(wc -l < selected.SHA256SUMS)" -eq 1
sha256sum --check selected.SHA256SUMS
tar -xzf "$NAME.tar.gz"
cd "$NAME"
sha256sum --check SHA256SUMS
```

Replace `OWNER/REPOSITORY` with the actual release repository. Use trusted
release downloads; checksums detect corruption and do not provide a separate
publisher signature. The archive contains all four binaries (`vnox-serverd`,
`vnox-gateway`, `vnox-voice-node`, `vnox-hub`), `config.example.toml` (from
`dev/config.toml`), `deploy/server/`, `deploy/central/`, `LICENSE`, `README.md`
and an internal `SHA256SUMS`. The external manifest hashes the release archives;
the internal manifest verifies their extracted contents.

GNU release binaries are built on Ubuntu 24.04 and need a compatible host glibc;
they are not guaranteed to run on older distributions such as Ubuntu 22.04.
Check compatibility on the target or build for it from source. The existing
[Central musl build instructions](../central/README.md#build-and-publish) cover
the older Central host separately.

## 2. Install binaries, service account and config

Run the following installation commands as an administrator from the extracted
release directory. On distributions with a different `nologin` path, adjust it.
Create the dedicated account once:

```sh
sudo useradd --system --user-group --home-dir /var/lib/vnox-server \
  --no-create-home --shell /usr/sbin/nologin vnox-server
sudo install -d -o vnox-server -g vnox-server -m 0700 /var/lib/vnox-server
sudo install -d -o root -g vnox-server -m 0750 /etc/vnox
sudo install -m 0755 vnox-serverd vnox-gateway vnox-voice-node vnox-hub /usr/local/bin/
sudo install -o root -g vnox-server -m 0640 config.example.toml /etc/vnox/config.toml
sudoedit /etc/vnox/config.toml
```

Keep the other example options, but replace these values in their existing TOML
sections (do not add duplicate sections):

```toml
[node]
name = "my-community"
address = "chat.example.org"

[gateway]
bind = "0.0.0.0:7600"
admin_bind = "127.0.0.1:7601"

[voice]
bind = "0.0.0.0:7700"

[storage]
data_dir = "/var/lib/vnox-server"
backend = "sqlite"
sqlite_path = "/var/lib/vnox-server/vnox.db"

[server]
mode = "private"
```

The distributed example binds gateway TCP 7600, voice UDP 7700 and admin HTTP
7601 to `127.0.0.1`. For remote clients change gateway and voice binds to the
host's reachable interface (the example above uses all IPv4 interfaces), set the
advertised node address, and configure NAT/forwarding if needed. Keep
`gateway.admin_bind` explicitly loopback-only: omitting it defaults to
`0.0.0.0:7601`. The admin HTTP endpoints have no public authentication gate.

Client admission also requires an explicit trusted Central issuer. Obtain the
issuer UUID and Ed25519 public key from your trusted Central operator through a
verified channel, then add:

```toml
[gateway.central_account]
issuer = "<trusted Central issuer UUID>"
public_key = "<64-character Ed25519 public key hex>"
```

Replace the placeholders before starting clients. Missing issuer trust rejects
every admission even when health is green. Do not derive trust from client
input or an unverified directory listing. Clients need valid Central account and
device proofs. Optional `gateway.admin_account_ids` contains Central account
UUIDs for node administration, never nicknames or device public keys.

## 3. TLS and file permissions

TLS 1.3 is always enabled on TCP 7600. With both TLS path options unset the
gateway creates `server_identity.json`, `tls/self-signed.pem` and the public
`tls/fingerprint.txt` under `/var/lib/vnox-server`. Preserve the identity across
updates and publish the SPKI SHA-256 fingerprint over a trusted channel so users
can verify their first connection. A changed identity changes trust pins.

For a CA certificate set both options under the existing `[gateway]` section:

```toml
tls_cert_path = "/etc/vnox/tls/fullchain.pem"
tls_key_path = "/etc/vnox/tls/privkey.pem"
```

Create `/etc/vnox/tls` as `root:vnox-server` mode `0750`; install the certificate
and private key as `root:vnox-server` mode `0640`. The service user must be able
to traverse their parent directories and read both files. Never make private
keys world-readable. Keep certificate renewal outside the service sandbox;
copy renewed files into these protected paths and restart `vnox-serverd`.
Direct ACME symlinks may target directories the service cannot read.

The unit uses `ProtectHome=true`, `ProtectSystem=strict`, `PrivateTmp=true`,
`NoNewPrivileges=true` and a private state directory. Its persistent write path
is only `/var/lib/vnox-server`; relative example storage paths must therefore be
replaced as above. Config and CA keys in `/etc/vnox` are read-only to the daemon.
Keep secrets out of home directories and temporary directories hidden by the
sandbox. This is a TLS LNEx TCP listener, not HTTP: an HTTP reverse proxy cannot
serve it. Any TCP proxy must pass TLS through; voice UDP needs its own route.

## 4. Enable, open ports and verify

```sh
sudo install -m 0644 deploy/server/vnox-serverd.service /etc/systemd/system/
sudo systemd-analyze verify /etc/systemd/system/vnox-serverd.service
sudo systemctl daemon-reload
sudo systemctl enable --now vnox-serverd
sudo systemctl status vnox-serverd
sudo journalctl -u vnox-serverd -n 100 --no-pager
curl --fail http://127.0.0.1:7601/health
```

Allow inbound **TCP 7600** and **UDP 7700** in the host firewall and provider
firewall; for example, on a host using UFW:

```sh
sudo ufw allow 7600/tcp
sudo ufw allow 7700/udp
```

Do not open admin TCP 7601 publicly. Verify listeners with `ss -lntup`, then test
an actual authenticated client connection and voice from another host. HTTP
health only confirms the gateway admin handler responds; it does not prove
Central admission, public routing, TLS trust or working voice.

## 5. Logs and binary updates

```sh
sudo journalctl -u vnox-serverd -f
sudo journalctl -u vnox-serverd --since today --no-pager
```

Logging uses `VNOX_LOG` (`info` in the unit). For temporary debugging use
`systemctl edit vnox-serverd` with `[Service]` and `Environment=VNOX_LOG=debug`,
then `daemon-reload` and restart. Restore `info` afterwards and redact secrets
before sharing logs.

Download each update into a new directory and repeat both checksum checks.
Read release notes for configuration/schema compatibility, take the paired
backup below, and keep the old binary. From the verified new archive:

```sh
set -eu
sudo systemctl stop vnox-serverd
sudo cp -p /usr/local/bin/vnox-serverd /usr/local/bin/vnox-serverd.previous
sudo install -m 0755 vnox-serverd /usr/local/bin/vnox-serverd
sudo systemctl restart vnox-serverd
sudo systemctl status vnox-serverd
curl --fail http://127.0.0.1:7601/health
sudo journalctl -u vnox-serverd -n 100 --no-pager
```

Retain the installed config and state. Update the standalone tools/Hub only if
used, with their own service stopped. If the unit changed, review and reinstall
it and run `daemon-reload`. There are no `serverd --check`, `--version` or
`--help` commands at present; record the release version and checksum yourself.
A binary rollback after migrations may require restoring the matching backup;
never overwrite a newer database blindly.

## 6. Consistent backup and restore

Back up the entire state directory together with `/etc/vnox`, including identity,
TLS material, database and any SQLite WAL/SHM files. A simple paired snapshot
uses downtime; run as an administrator, with a private backup destination:

```sh
set -eu
BACKUP=/var/backups/vnox-server/$(date -u +%Y%m%dT%H%M%SZ)
sudo install -d -m 0700 "$BACKUP"
sudo systemctl stop vnox-serverd
# Confirm it is stopped before copying; keep it stopped if a copy fails.
test "$(sudo systemctl show -p ActiveState --value vnox-serverd)" = inactive
sudo cp -a /var/lib/vnox-server "$BACKUP/state"
sudo cp -a /etc/vnox "$BACKUP/config"
sudo systemctl start vnox-serverd
```

For an online **database-only** snapshot, SQLite's backup API handles WAL:
`sudo sqlite3 /var/lib/vnox-server/vnox.db ".backup '/private/backup/vnox.db'"`.
Prepare a restricted destination first. Pair it with the identity/config/TLS
snapshot and record its time. Never copy only a live `.db` file: committed rows
may still exist in `-wal`. Do not delete WAL/SHM files to force a backup.

To restore, stop the service, preserve the current state elsewhere, and restore
the selected paired snapshot into an empty `/var/lib/vnox-server` and the matching
config into `/etc/vnox`. Do not mix an old DB with newer WAL/SHM files. Restore
state ownership to `vnox-server:vnox-server`, state directory mode `0700` and
private file modes; config/TLS ownership stays `root:vnox-server` with the modes
above. Start the service and verify health, unchanged identity/fingerprint,
authenticated chat and voice. Encrypt off-host backups, restrict access and test
a restore separately before relying on them.

## Nix alternative and foreground launch

From the server source checkout, `nix build --no-write-lock-file .#vnox-server`
provides `result/bin/vnox-serverd`, `vnox-gateway` and `vnox-voice-node`.
This flake package does not currently include `vnox-hub` or configure a service.
For a foreground launch with an operator-prepared config:

```sh
./result/bin/vnox-serverd --config /absolute/path/config.toml
```

For systemd on NixOS use a declarative service with `ExecStart` referencing the
package's store path and the same account, state/config paths and hardening;
the supplied `/usr/local/bin` unit targets conventional Linux installations.
Keep the selected store path rooted across garbage collection. To build from
source instead, use the project's dev shell; see [development config](../../dev/README.md).
