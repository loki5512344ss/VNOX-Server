# Olm DM peer account resolution

Status: authoritative additive LNEx v4 contract, 2026-12-04. Supports Phase 2
of `../../../design/MERGE_PLAN.md` and the existing
[Phase 1 device directory](lnex-phase1.md).

## Wire contract

Append exactly this field to the existing `DmStartResponse` in
`protocol/lnex.proto`:

```protobuf
string other_account_id = 6;
```

Tags 1–5 retain their existing meanings. `other_user_id` remains the other
participant's AUTH device ID (64 lowercase hexadecimal characters), not an
account UUID. `other_account_id` is that device's canonical lowercase hyphenated
Central account UUID, or the empty string if the device has no Phase 1
registration. It refers to the existing DM participant, without changing DM
membership, message history, unread counts, or nickname behavior.

## Authoritative source and offline behavior

Resolve `other_account_id` only by looking up `lnex_devices.account_id` with
`device_id = other_user_id`. Phase 1 registration binds the authenticated AUTH
device to the admitted, verified Central account, globally and immutably.
This durable binding survives gateway/storage reopen and is available when
the peer has no online session. SQLite and PostgreSQL use the same mapping.

Do not infer an account from the request payload, nickname, current session
metadata, or the AUTH key itself. An unknown or unregistered device yields an
empty string even if its supplied target ID looks like an account UUID. Storage
failures propagate rather than manufacturing account metadata.

## Security and client behavior

Keep the existing authenticated DM-start flow and target block ACL check before
any successful response. This is public account metadata, mirroring existing
`MemberInfo` account metadata; it grants no new DM membership or authorization.
The extension exposes no private keys, Olm accounts/sessions, pickles, prekeys,
opaque blobs, or other crypto state. Server-side encryption is outside scope.

An Olm caller must fail closed when this field is absent or empty: the peer's
account is unresolved. Never substitute the AUTH device ID as an account ID,
and never fall back automatically to plaintext or legacy encryption. A resolved
account enables the existing Phase 1 directory/prekey flow; it does not itself
provide SAS or cross-signing verification.

## Compatibility

This is additive protobuf metadata on the existing DM-start response. Old peers
ignore unknown tag 6. New peers decode old responses without tag 6 as an empty
string and handle the peer as unresolved for Olm. There are no new packet IDs,
HELLO/AUTH changes, capability fields, transport changes, or protocol-version
changes. LNEx remains v4 with the existing TLS/protobuf framing.
