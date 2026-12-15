# LiveKit prototype verification (stage 3, feat/livekit-e2e)

End-to-end check of the LiveKit voice prototype on one machine:
self-hosted `livekit-server` reachable at `wss://[::1]:7880`, two prototype
clients (`vnox-livekit-proto`) in one room. Token contract:
[livekit-token.md](livekit-token.md); design: `../../../design/architecture/livekit.md`.

Status: server side and token/TLS checks verified on the reference machine;
the two-client media checks (mutual `TrackSubscribed`, audio peak, ICE pairs,
rustls native-roots rejection) are executed with the `vnox-livekit-proto`
binary and recorded in the "Pending client binary" section below — they were
not run in the environment where this document was first committed because
the client binary build was deferred.

## 1. Test environment

- livekit-server `docker.io/livekit/livekit-server` v1.14.0, dev keys
  `devkey` / `secret` (`--dev` key contract).
- Note: livekit-server 1.14 has no built-in TLS listener for the main
  signal port (TLS flags exist only for TURN/WebTransport), so the
  reference deployment terminates TLS in front of it — the standard
  self-hosted layout. `livekit-server` itself binds `127.0.0.1:17880`
  (plain signal) in host network; a caddy instance serves
  `https://[::1]:7880` with a self-signed certificate (SAN `IP:::1`,
  `DNS:localhost`) and reverse-proxies to `127.0.0.1:17880`.
  Clients therefore talk `wss://[::1]:7880` — the public contract is
  "IP-only IPv6 + WSS".

## 2. Commands

Server (docker, host network):

```sh
docker run -d --name vnox-livekit-e2e --network host \
  -v "$LKCERT:/lk:ro" docker.io/livekit/livekit-server --config /lk/config-plain.yaml
# config-plain.yaml: port 17880, bind 127.0.0.1, keys devkey: secret,
# rtc tcp 17881 / udp 17882
```

TLS terminator on `[::1]:7880` (caddy, self-signed cert with `IP:::1` SAN):

```sh
caddy run --config Caddyfile
# https://[::1]:7880 { tls cert.pem key.pem; reverse_proxy 127.0.0.1:17880 }
```

JWT generation (HS256, `iss=devkey`, video grant
`roomJoin/room/canPublish/canSubscribe`, `canPublishData=false`,
`exp = now + 300`):

```js
const crypto = require('crypto');
const b64 = o => Buffer.from(JSON.stringify(o)).toString('base64url');
const now = Math.floor(Date.now() / 1000);
const payload = {
  iss: 'devkey', sub: identity, exp: now + 300, nbf: now - 10,
  video: { roomJoin: true, room, canPublish: true, canSubscribe: true, canPublishData: false },
};
const data = b64({ alg: 'HS256', typ: 'JWT' }) + '.' + b64(payload);
console.log(data + '.' + crypto.createHmac('sha256', 'secret').update(data).digest('base64url'));
```

Two identities: `proto-a`, `proto-b`, room `vnox-proto`.

Client prototype (built from branch `feat/livekit-proto-client`,
binary `vnox-livekit-proto`, feature `livekit-proto`):

```sh
VNOX_LOG=debug ./vnox-livekit-proto --url wss://[::1]:7880 --token "$(cat token-a.jwt)" --room vnox-proto
VNOX_LOG=debug ./vnox-livekit-proto --url wss://[::1]:7880 --token "$(cat token-b.jwt)" --room vnox-proto
```

## 3. Verified

- **Server up on `[::1]:7880` (WSS).** `curl -k https://[::1]:7880/` → HTTP 200
  through the TLS terminator; livekit-server signal port confirmed plain on
  `127.0.0.1:17880` (HTTP 200).
- **Valid JWT is accepted over WSS.** A WebSocket signal connection to
  `wss://[::1]:7880/rtc?access_token=<proto-a JWT>` results in a successful
  room join; server log records participant `proto-a` in room `vnox-proto`
  with grants `RoomJoin=true, Room=vnox-proto, CanPublish=true,
  CanSubscribe=true, CanPublishData=false` — exactly the contract in
  livekit-token.md.
- **Invalid token is rejected.** Same request with a corrupted signature →
  server answers HTTP 401 `invalid authorization token: token signature is
  invalid` (logged as `error handling request {"status": 401, "path": "/rtc"}`).
- **Self-signed certificate is not trusted by default TLS stacks.**
  `curl https://[::1]:7880/` (system trust store, no `-k`) fails with
  exit code 60 (certificate verify failed); `curl -k` succeeds. This is the
  expected behavior for the `rustls-tls-native-roots` client feature: native
  roots reject the self-signed IP certificate, so a production deployment
  needs a publicly trusted IP certificate (ACME IP certificates) or an
  explicitly installed root.

## 4. Pending client binary (blocked on the `vnox-livekit-proto` build)

Run two instances as in section 2 and check, with `VNOX_LOG=debug`:

- both clients log `remote track subscribed` for each other (mutual
  `TrackSubscribed`);
- `remote audio frame` lines with `peak` > 100 on both sides (audio path);
  on a machine without a microphone this is proven with a pipewire null-sink
  loopback as the capture source — that limitation must be recorded;
- ICE candidate pairs in debug logs are IPv6 (`::1` / ULA) pairs;
- connect with a bad token fails with the server 401 above surfaced as
  `LiveKit connect failed`;
- connect to `wss://[::1]:7880` with `rustls-tls-native-roots` fails TLS
  verification against the self-signed cert (client-side counterpart of the
  curl check in section 3).

## 5. Limitations

- livekit-server 1.14 serves the signal port without built-in TLS; the
  reference setup terminates TLS in caddy. Production install (stage 2,
  `deploy/livekit/install.sh`) must provision a trusted IP certificate.
- The reference machine has a USB headset capture device; audio-peak proof
  without a real microphone relies on a pipewire null-sink loopback, which is
  a lab workaround, not the product path.
- Two-client media checks (section 4) were not executed in the document's
  initial environment; the server/token/TLS facts in section 3 were verified
  there directly.
