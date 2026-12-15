# Self-hosted LiveKit next to Vnox

Vnox can run a self-hosted [LiveKit](https://livekit.io) server next to the
gateway and issue short-lived room tokens over LNEx
(`MediaSessionRequest` 0x0258 / `MediaSessionResult` 0x0259, capability
`livekit_voice_v1`). The legacy UDP voice path is untouched. The token contract
is `docs/02-protocol/livekit-token.md`.

## Components and ports

| Port | Protocol | Purpose |
|---|---|---|
| 7880 | TCP (WSS/HTTP) | LiveKit endpoint clients connect to (`wss://…:7880`) |
| 7881 | TCP | RTC TCP fallback |
| 7882 | UDP | RTC UDP media |

TURN is disabled; WebRTC uses host candidates / direct UDP, which works for
LAN and public-IP deployments. Enable TURN in `livekit.yaml` only if clients
are behind symmetric NAT.

Both IPv4 and IPv6 are bound (`0.0.0.0` and `::`). The wss URL may use either
an IPv4 literal (`wss://203.0.113.10:7880`) or an IPv6 literal
(`wss://[2001:db8::1]:7880`) — brackets are required for IPv6.

## One-command install (clean Linux VPS)

```sh
sudo deploy/livekit/install.sh            # add --ipv6 to prefer the IPv6 URL
```

The script is idempotent and:

1. installs Docker + the compose plugin if missing (Debian/Ubuntu/Fedora/RHEL);
2. generates random API keys into `deploy/livekit/livekit.yaml`
   (git-ignored, `chmod 600` via umask);
3. checks that port 7880 is free;
4. starts `livekit/livekit-server` via `deploy/livekit/docker-compose.yml`;
5. prints the `[livekit]` section (url / api_key / api_secret) for the gateway
   config and the final `wss://` URL.

For local development only, `dev/livekit.yml` runs the same server with the
well-known dev keys (`devkey` / `devsecret…`) — never use them on a public
host.

## Certificate on a bare IP (no domain)

`wss://` requires a certificate the browser trusts. Without a domain, Let's
Encrypt can issue one for the IP literal itself (ACME IP identifiers,
RFC 8738):

```sh
sudo deploy/livekit/cert-ip.sh                 # auto-detects IPv4/IPv6
sudo deploy/livekit/cert-ip.sh --ipv4 203.0.113.10 --ipv6 2001:db8::1 --email you@example.org
```

Requirements: TCP/80 must be open and free for the http-01 challenge. The
script prefers `certbot` (installs a `certbot.timer` for auto-renewal), falls
back to `acme.sh` (its own cron renewal), writes `certs/fullchain.pem` +
`certs/privkey.pem` (git-ignored) and adds the `tls:` block to `livekit.yaml`.
Then restart: `docker compose -f deploy/livekit/docker-compose.yml restart livekit`.

## Gateway configuration

```toml
[livekit]
url = "wss://203.0.113.10:7880"   # or wss://[2001:db8::1]:7880
api_key = "…"                     # must match the key in livekit.yaml
api_secret = "…"                  # signs the JWTs (HS256) — keep out of git
enabled = true
```

Rules enforced at startup: `enabled = true` requires `url`, `api_key` and
`api_secret`; `url` must start with `wss://` (or `ws://` for local tests);
`api_secret` must be at least 16 characters. Without an active `[livekit]`
section the gateway omits `livekit_voice_v1` from `Session` (field 10) and
answers every `MediaSessionRequest` with a not-supported error.

## Keys outside git

- `deploy/livekit/livekit.yaml` (API key + secret) and `deploy/livekit/certs/`
  are listed in `.gitignore`.
- The gateway's `[livekit]` section contains `api_secret`: keep that config file
  outside the repository or in a private include, with `chmod 600`.
- Rotate by regenerating `livekit.yaml` and updating the gateway config, then
  restart both services.

## Verifying

```sh
docker compose -f deploy/livekit/docker-compose.yml ps
curl -k https://<ip>:7880/            # answers without a valid cert only with -k
```

With a certificate on the IP, `wss://<ip>:7880` connects from browsers
without a domain. A wrong/expired certificate must make clients fail the TLS
handshake (covered in the stage-3 end-to-end verification).
