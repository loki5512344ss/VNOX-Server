# LiveKit prototype verification (stage 3, feat/livekit-e2e)

End-to-end check of the LiveKit voice prototype on one machine:
self-hosted `livekit-server` reachable at `wss://[::1]:7880`, two prototype
clients (`vnox-livekit-proto`) in one room. Token contract:
[livekit-token.md](livekit-token.md); design: `../../../design/architecture/livekit.md`.

Status: server, token, TLS and two-client audio checks verified on one machine
(section 4). Not yet verified: an IPv6 ICE pair with IPv4 disabled, two clients
from different external networks, certificate renewal.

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

## 4. Two-client media check

Setup: livekit-server 1.14.0 (also run on 1.13.11 with the same result) behind a
TLS terminator on `[::1]`, with a certificate chain "test CA → leaf with
`IP:::1` SAN". The leaf must be a non-CA end-entity certificate: the client's
rustls stack refuses a self-signed CA certificate used as the server certificate
(`CaUsedAsEndEntity`). Each client ran against its own isolated PipeWire graph
with a virtual microphone and a virtual output. Client A's microphone was fed a
440 Hz sine tone; client B's output was recorded.

| Check | Result |
|---|---|
| Connect over `wss://[::1]` with a CA-signed IP certificate, CA supplied through `SSL_CERT_FILE` | passed |
| Connect with default roots (CA not trusted) | rejected, `invalid peer certificate: UnknownIssuer` |
| Connect with a corrupted token | rejected, HTTP 401 `token signature is invalid` |
| Mutual publish and subscribe | passed, `track subscribed` on both sides |
| Audio path A → B | passed: 1286 frames with peak above threshold; the recording of B's output has a max level of −20.6 dB against −91 dB without audio, and its zero-crossing rate (0.0179) matches 440 Hz |
| Selected ICE pair is IPv6 | **not verified**: the server selected the IPv4 host pair `192.168.0.x:27882` (loopback signalling, host candidates) |
| Selected ICE pair with IPv4 disabled | not run |

Notes found during the check:

- The client must subscribe to room events before publishing the microphone.
  `TrackSubscribed` fires within milliseconds of the join; a subscription made
  after audio-device setup misses it and the remote track is never played.
- libwebrtc logs `Bundled payload type collision` for Opus payload type 111 while
  applying the server's offer. It is logged at error level, media still flows, and
  it comes from the SDK's stereo SDP munging in single-peer-connection mode.
- With no microphone, the check relies on a virtual PipeWire source; it proves the
  client and server media path, not capture-device behaviour.

## 5. Limitations

- livekit-server 1.14 serves the signal port without built-in TLS; the
  reference setup terminates TLS in caddy. Production install (stage 2,
  `deploy/livekit/install.sh`) must provision a trusted IP certificate.
- Audio proof relies on a virtual PipeWire microphone and output, which is
  a lab setup and not the product path.
