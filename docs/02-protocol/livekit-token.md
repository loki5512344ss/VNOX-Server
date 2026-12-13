# LNEx v4 additive: LiveKit voice token (MediaSession)

Status: draft contract, written before implementation. Design:
`../../../design/architecture/livekit.md` (section 5). Additive to LNEx v4;
no version bump; legacy UDP voice (`VoiceSession` 0x0012 / `VoicePacket` 0x0010)
is untouched until the LiveKit path is proven.

## 1. Capability negotiation

- `Session`: `bool livekit_voice_v1 = 10` (fields 5–9 are taken; 10 is free).
  Gateway advertises true only when a LiveKit server is configured and reachable
  at startup; otherwise the field is omitted.
- `ClientFeatures` (0x0232): `bool livekit_voice_v1 = 5` (fields 1–4 are taken).
  Client reports it after SESSION, like `lnex_phase1`.
- Old gateway omits tag10 → new client disables the feature; old client ignores
  tag10 and never sends the new packets. New packets are sent only after positive
  negotiation. No unsolicited packets.

## 2. Packets

Free IDs after 0x0257:

| ID | PacketId | Direction |
|---|---|---|
| 0x0258 | MediaSessionRequest | client → gateway |
| 0x0259 | MediaSessionResult | gateway → client |

Client-sent `MediaSessionResult` is invalid (generic `InvalidPacket`).

## 3. Protobuf schema

```proto
message MediaSessionRequest { string request_id = 1; string channel_id = 2; }
message MediaSessionReply {
  string channel_id = 1;
  string url = 2;          // wss://… LiveKit endpoint
  string token = 3;        // LiveKit AccessToken JWT, one room
  string room = 4;
  string participant_identity = 5;
  uint64 expires_at = 6;   // unix seconds
  uint64 generation = 7;   // room generation, for revocation checks
}
message MediaSessionResult {
  string request_id = 1;
  oneof outcome { MediaSessionReply result = 2; Phase1Error error = 3; }
}
```

## 4. Server rules

- The request is valid only for the session's currently joined and permitted
  voice channel; gateway re-checks session, membership, ban and `VOICE_SPEAK` /
  listen rights on every request.
- Gateway picks `room` and `participant_identity` itself; client-supplied values
  are ignored.
- The result is addressed to the requesting session only: never broadcast,
  never written to logs or audit payloads (audit records the event, not the token).
- JWT grants: `roomJoin` for the room, `canPublish` iff the session may speak,
  `canSubscribe` iff it may listen, `canPublishData = false`, source `microphone`
  only, no admin grants. TTL 60 s (issue window, not call duration); LiveKit
  refreshes tokens of connected participants itself.
- Revocation acceptance: kicked/revoked participants must not rejoin with old
  or refreshed JWTs; if the chosen LiveKit release cannot enforce this, the
  LiveKit mode stays disabled.
- Rate limit: token issuance uses the session rate limiter (same bucket as chat).
