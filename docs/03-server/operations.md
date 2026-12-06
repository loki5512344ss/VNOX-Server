# Operations

These commands assume the [community server installation](../../deploy/server/README.md):
`vnox-serverd`, service account `vnox-server`, config `/etc/vnox/config.toml` and
state `/var/lib/vnox-server`. Central Hub has a
[separate unit and backup procedure](../../deploy/central/README.md).

## Health and metrics

The admin HTTP listener in the distributed config is **`127.0.0.1:7601`**:

```sh
curl --fail http://127.0.0.1:7601/health
curl --fail http://127.0.0.1:7601/version
curl --fail http://127.0.0.1:7601/metrics
sudo systemctl status vnox-serverd
ss -lntup
```

`/metrics` exposes Prometheus text. Scrape it locally, for example:

```yaml
scrape_configs:
  - job_name: vnox
    static_configs:
      - targets: ['127.0.0.1:7601']
    scrape_interval: 15s
```

Set `gateway.admin_bind = "127.0.0.1:7601"` explicitly; its omitted default is
`0.0.0.0:7601`. These endpoints are not a public management interface. TCP 7600
is the TLS client listener, not HTTP. Health does not prove Central admission or
voice delivery; also test an authenticated client and voice from a remote host.

## Logs

```sh
sudo journalctl -u vnox-serverd -f
sudo journalctl -u vnox-serverd --since today --no-pager
```

The daemon uses `VNOX_LOG` (`info` in the unit), not a `[logging]` TOML section.
For temporary debug output, use `systemctl edit vnox-serverd`:

```ini
[Service]
Environment=VNOX_LOG=debug
```

Then run `sudo systemctl daemon-reload` and `sudo systemctl restart vnox-serverd`.
Return to `info` afterwards; restrict log access and redact credentials and
personal data before sharing. Configure journal retention for the host's disk budget.

## Backup and restore

| Path | Contents |
|---|---|
| `/var/lib/vnox-server/server_identity.json` | Stable Ed25519 server identity; critical to preserve |
| `/var/lib/vnox-server/tls/` | Self-signed certificate and public SPKI fingerprint |
| `/var/lib/vnox-server/vnox.db` and SQLite sidecars | Chat, accounts and server state |
| `/etc/vnox/` | Config, Central trust settings and any configured CA private key/certificate |

Use the [paired stopped-service backup and restore procedure](../../deploy/server/README.md#6-consistent-backup-and-restore)
to copy the complete state and configuration together while the daemon is
stopped. Retain SQLite `-wal`/`-shm` sidecars if present. Never copy only the live
database file: committed data may still reside in WAL. For a live database-only
snapshot use SQLite's backup API (`sqlite3 ... ".backup ..."`) to a private
destination; pair it with identity/TLS/config backups.

Restore into an empty state directory with the daemon stopped, preserve the
current state separately first, and never mix old database files with newer WAL
files. Restore the `vnox-server` ownership, private state modes and protected
root-owned config/key modes before starting. Verify the identity/fingerprint,
health, chat and voice after restoration. Keep encrypted off-host copies and
test restoration in isolation.

## Binary upgrades

Download the new release into a fresh directory; verify the external archive
SHA256 and then the extracted internal `SHA256SUMS`. Read release notes, take a
paired backup and retain the installed binary. Stop `vnox-serverd`, install the
verified new binary at `/usr/local/bin/vnox-serverd`, and restart it. See the
[exact update commands](../../deploy/server/README.md#5-logs-and-binary-updates).

Keep config and state across updates. Reinstall a changed unit only after review,
then run `daemon-reload`. Check status, journal, admin health and a real client
connection after restarting. The current daemon does not implement `--check`,
`--version` or `--help`; record the release version and binary checksum yourself.
Migration compatibility determines whether a binary-only rollback is safe.

## Security and troubleshooting

- Keep gateway TCP 7600 and voice UDP 7700 reachable on the intended interface;
  the distributed example binds both to loopback. Keep admin TCP 7601 private.
- Run as `vnox-server` with the supplied unit's filesystem hardening. Store all
  writable state under `/var/lib/vnox-server`; home and private temporary paths
  are unsuitable for config/keys.
- Keep `/etc/vnox/config.toml` and CA private keys readable by the service group
  only (`root:vnox-server`, `0640`, parent directories `0750`). Install renewed
  CA material outside the sandbox and restart to load it.
- Preserve `server_identity.json` and verify/publish `tls/fingerprint.txt` through
  a trusted channel. Do not silently replace an identity after a startup failure.
- Configure the correct trusted Central issuer UUID/public key under
  `gateway.central_account`. Missing trust rejects all clients; public directory
  membership is not admission trust. Node admin IDs must be Central account UUIDs.
- Use the combined daemon for voice: separate gateway/relay processes do not yet
  exchange credentials. Open UDP separately from TCP and verify NAT/firewall paths.
- Keep private server mode unless deliberately testing future federation work;
  a config flag alone does not establish federation support.
