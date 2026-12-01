# LNEx v4 additive Phase 1: devices, delivery and opaque data

Status: authoritative implementation contract, 2026-12-01. Implements Phase 1 of
`../../../design/MERGE_PLAN.md`. These are conservative Phase 1 decisions, not a
claim that Olm clients or cross-signing are already implemented.

## 1. Existing transport and compatibility

Use existing TLS 1.3 + LNEx v4, with its 12-byte big-endian header (`u16 packet_id,
u16 flags, u32 sequence, u32 payload_length`) and **protobuf** payloads. The brief's
JSON assumption and the index's older plain-TCP/JSON wording are obsolete. Keep
flags zero and current independent per-direction connection sequences; sequence
is neither request correlation nor durable ordering. `gateway/src/net/io.rs`
limits protobuf payload bytes to 4,194,304; count full encoded messages, including
protobuf tags, lengths and metadata, not just ciphertext. Use prost and existing
`to_payload`/`io::send_frame`, with no new codec, transport or dependency.

Add protobuf `bool lnex_phase1 = 9` to `Session` and `bool lnex_phase1 = 4` to
`ClientFeatures` (0x0232). Gateway advertises true only after migrations succeed
and all handlers are installed. A capable client reports this flag after SESSION
using existing ClientFeatures, including its other supported flags. Refuse Phase 1
requests until reported. An old gateway omits tag9, so a new client disables the
feature; an old client ignores tag9 and sends no new packets. No unsolicited new
packets. Do not add AUTH/HELLO fields: signature transcripts re-encode them.
No protocol-version bump: v4 admission, legacy E2EE and voice/UDP remain unchanged.

| ID | PacketId / protobuf message | Direction |
|---|---|---|
| 0x0250 | DeviceRequest | client → gateway |
| 0x0251 | DeviceResult | gateway → client |
| 0x0252 | ToDeviceRequest | client → gateway |
| 0x0253 | ToDeviceResult | gateway → client |
| 0x0254 | OpaqueBlobRequest | client → gateway |
| 0x0255 | OpaqueBlobResult | gateway → client |

These six IDs are free in the inspected PacketId enum/from_u16. Add both mappings.
Client-sent Result packets are invalid commands: return existing generic
InvalidPacket, without mutation. No broadcast delivery path is introduced.

## 2. Exact protobuf schema and correlation

Append these definitions to `protocol/lnex.proto` (existing package `lnex`). Tags
below are allocated, not illustrative. All identifiers are canonical lowercase
hyphenated UUID text except device_id: exactly 64 lowercase hex AUTH-key chars.
Key/ordinal counters are decimal text 1..i64::MAX, without leading zero. Public
keys and ciphertext use protobuf bytes, **not hex/base64/JSON strings on wire**.

```protobuf
enum Phase1ErrorCode {
  PHASE1_ERROR_CODE_UNSPECIFIED = 0;
  PHASE1_ERROR_CODE_INVALID_REQUEST = 1;
  PHASE1_ERROR_CODE_CAPABILITY_REQUIRED = 2;
  PHASE1_ERROR_CODE_UNAUTHORIZED = 3;
  PHASE1_ERROR_CODE_DEVICE_REQUIRED = 4;
  PHASE1_ERROR_CODE_FORBIDDEN = 5;
  PHASE1_ERROR_CODE_NOT_FOUND = 6;
  PHASE1_ERROR_CODE_CONFLICT = 7;
  PHASE1_ERROR_CODE_PREKEY_EXHAUSTED = 8;
  PHASE1_ERROR_CODE_QUOTA_EXCEEDED = 9;
  PHASE1_ERROR_CODE_RATE_LIMITED = 10;
  PHASE1_ERROR_CODE_INTERNAL = 11;
}
message Phase1Error { Phase1ErrorCode code = 1; string message = 2; }
message DeviceBundle {
  bytes identity_ed25519 = 1;
  bytes identity_curve25519 = 2;
}
message PublicDevice {
  string account_id = 1; string device_id = 2; DeviceBundle bundle = 3;
}
message PublicPrekey { string key_id = 1; bytes key = 2; }
message DeviceRegister { DeviceBundle bundle = 1; }
message DeviceList { string account_id = 1; }
message DevicePublishPrekeys { repeated PublicPrekey prekeys = 1; }
message DeviceClaimPrekey { string account_id = 1; string device_id = 2; }
message DevicePrekeyCount {}
message DeviceRequest {
  string request_id = 1;
  oneof body {
    DeviceRegister register = 2; DeviceList list = 3;
    DevicePublishPrekeys publish_prekeys = 4;
    DeviceClaimPrekey claim_prekey = 5; DevicePrekeyCount prekey_count = 6;
  }
}
message DeviceRegisterReply { PublicDevice device = 1; }
message DeviceListReply { repeated PublicDevice devices = 1; }
message DevicePublishPrekeysReply { uint32 available = 1; }
message DeviceClaimPrekeyReply { PublicDevice device = 1; PublicPrekey prekey = 2; }
message DevicePrekeyCountReply { uint32 available = 1; }
message DeviceReply {
  oneof body {
    DeviceRegisterReply register = 1; DeviceListReply list = 2;
    DevicePublishPrekeysReply publish_prekeys = 3;
    DeviceClaimPrekeyReply claim_prekey = 4;
    DevicePrekeyCountReply prekey_count = 5;
  }
}
message DeviceResult {
  string request_id = 1;
  oneof outcome { DeviceReply result = 2; Phase1Error error = 3; }
}
message ToDeviceSend {
  string recipient_account_id = 1; string recipient_device_id = 2;
  string algorithm = 3; uint32 message_type = 4; bytes ciphertext = 5;
}
message ToDevicePull { uint32 limit = 1; }
message ToDeviceAck { repeated string delivery_ids = 1; }
message ToDeviceRequest {
  string request_id = 1;
  oneof body { ToDeviceSend send = 2; ToDevicePull pull = 3; ToDeviceAck ack = 4; }
}
message ToDeviceEnvelope {
  string delivery_id = 1; string ordinal = 2;
  string sender_account_id = 3; string sender_device_id = 4;
  bytes sender_key = 5; string algorithm = 6;
  uint32 message_type = 7; bytes ciphertext = 8;
}
message ToDeviceSendReply { string delivery_id = 1; string ordinal = 2; }
message ToDevicePullReply { repeated ToDeviceEnvelope messages = 1; bool has_more = 2; }
message ToDeviceAckReply { uint32 removed = 1; }
message ToDeviceReply {
  oneof body {
    ToDeviceSendReply send = 1; ToDevicePullReply pull = 2; ToDeviceAckReply ack = 3;
  }
}
message ToDeviceResult {
  string request_id = 1;
  oneof outcome { ToDeviceReply result = 2; Phase1Error error = 3; }
}
message OpaqueBlobPut { string key = 1; bytes ciphertext = 2; }
message OpaqueBlobGet { string key = 1; }
message OpaqueBlobDelete { string key = 1; }
message OpaqueBlobRequest {
  string request_id = 1;
  oneof body { OpaqueBlobPut put = 2; OpaqueBlobGet get = 3; OpaqueBlobDelete delete = 4; }
}
message OpaqueBlobPutReply { string key = 1; }
message OpaqueBlobGetReply { string key = 1; bytes ciphertext = 2; }
message OpaqueBlobDeleteReply { string key = 1; bool removed = 2; }
message OpaqueBlobReply {
  oneof body {
    OpaqueBlobPutReply put = 1; OpaqueBlobGetReply get = 2;
    OpaqueBlobDeleteReply delete = 3;
  }
}
message OpaqueBlobResult {
  string request_id = 1;
  oneof outcome { OpaqueBlobReply result = 2; Phase1Error error = 3; }
}
```

Missing request body, bundle/key objects or required semantic scalar values are
invalid_request. Enforce constraints after prost decode; ordinary protobuf unknown
fields are ignored, defaults/duplicate singular/oneof fields follow prost semantics.
Ignored fields never grant authority. Unknown algorithms, message_type outside 0/1
and invalid known values are rejected. Result.outcome MUST contain exactly one
success or error; nested reply body matches the request operation. No success-shaped
error, unspecified error code or result with missing nested required messages.

Echo request_id on every success/failure, including bad operations. Malformed or
unrecoverable UUID uses empty request_id; recover a valid tag1 only with bounded
protobuf parsing, never execute partially decoded commands. At most one response
per request on its originating stream, only after commit. Correlation is request_id,
not packet sequence. For response-lost send/claim retry, reuse request_id and the
same semantic body. Other operations have the repeat behavior specified below.

Error meaning: invalid_request = decode/field/size invalid; capability_required =
feature not reported; unauthorized = no admitted session; device_required = no
registered acting device; forbidden = device belongs to a different account;
not_found = addressed public target/device or blob absent; conflict = immutable
identity/prekey-ID/replay-body mismatch; prekey_exhausted = no one-time key;
quota_exceeded = storage/fairness quota; rate_limited = existing session limiter
or durable initiating-account mutation budget refusal (section 6.1);
internal = storage failure, retry same request ID. Error messages <=160 ASCII bytes,
no SQL/keys/ciphertext/details about a different owner. Well-framed application
errors do not disconnect; framing failures retain current connection-close behavior.

## 3. Authenticated device identity and public key discovery

Owner is verified Central UUID `Session.account_id`, never nickname/token/payload.
Current `Session.user_id` is hex Ed25519 AUTH key and is stable across reconnect;
Phase 1 device_id is exactly that value. `session_id` is the transient UUID. Construct
`Phase1Actor { account_id, device_id }` only from this admitted session. Validate
formats; never fall back from missing account_id to user_id. Fresh Central proof
binds account/key again on reconnect; do not accept arbitrary device selectors.

Register globally binds device_id to account, durably. A different account cannot
claim that key, nor can another AUTH key on the same account act as that device.
All later operations require a matching stored actor row. Concurrent sessions with
the same account/key represent the same device; no extra session-local bind flag.
Always recheck durable ownership. Exact register repeat succeeds, different identity
bundle conflicts without mutation. Identity reset/reassignment/revocation is NOT
exposed: new identity requires a fresh AUTH key/device. No device deletion/eviction.

DeviceBundle has exactly two 32-byte public keys, immutable per registered device;
these Olm identities need not equal the AUTH key. Never accept private account/session
pickles as a bundle. Public directory reads are explicitly addressed: any admitted,
registered, capable local device can list another registered account's public devices
and claim a target prekey, online or offline. No list-all-account endpoint. Unknown
account list succeeds empty; results sort by device_id. This allows bootstrap before
a DM/friendship/guild exists. Existing DM/block ACL is not silently claimed to cover
this separate primitive. Durable initiating-account/target claim budgets and
sender queue shares (section 6.1) bound one account's short-term consumption,
without eliminating multi-account or long-duration abuse.

Register starts with no prekeys. Publish/refill accepts 1..100 PublicPrekey values,
each a 32-byte Curve25519 public one-time key. IDs are unique/increasing within batch
and strictly above the durable highest EVER published key_id for that device. Validate
and insert all or none, never replace/resurrect old IDs. Reject duplicate public-key
bytes in the batch or currently active pool. Clients MUST NOT republish consumed
private/public key material under a fresh ID; the server does not retain an
unbounded history of key-material hashes. At most 100 active keys.
PrekeyCount returns only the caller's own available count. A publish retry with old
IDs conflicts even if identical; after uncertain publish, count/refill with fresh
higher IDs, never reuse consumed material. Highest ID survives consumption/restart.

Claim atomically removes the lowest available key_id and returns it plus immutable
target PublicDevice. Two distinct claims MUST NOT receive the same published
(device_id,key_id) record. Retry the
same claimant/request_id/body returns its original key for seven days, consuming
none; altered body conflicts. Exhausted target returns prekey_exhausted. No extra
durable budget charge occurs for a retained identical receipt replay;
fresh successful claims must pass both account and account/target budgets in 6.1.
No fallback or signed prekey format is needed initially. This supplies future LockNet Olm
bootstrap; directory alone is NOT peer verification against a malicious gateway.
Olm implementation, WoT/SAS/QR and cross-signing remain outside Phase 1.

## 4. Durable to-device send / pull / ack

Send addresses ONE registered recipient account/device; no wildcard/batch/broadcast
send. Clients explicitly fan out to devices. Algorithm MUST equal
`ln.encryption.olm.v1`; message_type is 0 (prekey) or 1 (normal). Ciphertext is opaque
1..16,384 raw bytes; server does not decrypt or parse Olm messages. No client-supplied
sender fields exist. Stamp envelope sender_account_id/device_id from admitted actor,
and sender_key from that device's registered identity_curve25519, never a payload.

In one transaction, send allocates globally unique server UUID delivery_id and
monotonic recipient-device ordinal (decimal text 1..i64::MAX), inserts queue and
sender retry receipt. Unique (sender account, sender device, send, request_id)
binds the canonical semantic operation to original reply. Identical retry returns
same delivery_id/ordinal even after ack within receipt retention; altered payload
conflicts. Success means durable commit, not recipient processing. Queue persists
offline, across reconnect/storage reopen/restart. NO pending queue TTL/drop policy.

Pull reads ONLY actor's account/device queue, ascending ordinal. limit MUST be
1..16 (zero is invalid, not a hidden default). Non-destructive reads may redeliver.
Build a prefix under BOTH item limit and full encoded ToDeviceResult byte budget;
use prost encoded_len/actual encoding including outer response/request_id/oneof
overhead, and has_more=true cost BEFORE appending each next item. Stop before
1,048,576 bytes. has_more is true exactly if pending rows remain after this prefix.
Fetch at most limit+1 bounded rows; do not read an unbounded queue then truncate.
If even first stored item cannot fit, return internal without mutation, not an
empty success loop or oversized frame. Current item limits already leave headroom,
but the byte-budget guard is mandatory and tested, not an assumed arithmetic bound.

No skip cursor: process/ack the prefix then pull next. At least once delivery:
recipient durably deduplicates delivery_id and acks after durable processing.
Concurrent sessions of one device may receive duplicates; no exclusive lease.
Ack accepts 1..64 distinct delivery UUIDs, removing ONLY rows where BOTH recipient
account AND device match actor. Missing/already acked/foreign IDs are silent no-ops;
removed counts local deletions only. Another device on the same account cannot ack.
Ack racing duplicate send cannot recreate the acknowledged item within retention.

Send/claim receipts live 604,800,000 ms (seven days) after first success. Send receipt
also remains while its queue item is pending. Expiry check/cleanup is transactional;
clients MUST NOT retry uncertain actions past seven days and must use fresh UUIDs
for new actions. Once eligible receipt expires, old-ID reuse has no dedup guarantee.
Receipts store SHA-256 of deterministic prost encoding of the typed operation body
(not request_id/raw unknown fields) and original success reply protobuf. No maps
in operation schema, so canonical re-encoding has stable field order. Errors create
no receipts. Maximum 4,096 live send+claim receipts per initiating account across
devices; reclaim expired eligible receipts before checking quota.
Retained identical send/claim replay precedes fresh-operation budget/quota checks
and does not charge them; the existing handler/session throttle still applies.
For these receipts, created_at and retention/cleanup comparisons use the effective
initiating-account time defined in 6.1. Only a fresh successful send/claim transaction
may reclaim that initiating account's eligible receipts; rollback preserves them.

## 5. Private device-scoped opaque data

Namespace is (admitted account_id, admitted device_id, key), with NO owner/device,
guild, channel or shared-account scope selectors in requests. Another device of
the same account cannot read/write/delete these blobs. Keys match exactly
`[a-z0-9][a-z0-9._-]{0,63}`; no slash/path interpretation, trimming or case folding.
Ciphertext is opaque 1..65,536 raw bytes; application encryption is client-owned.

Put atomically upserts, last committed writer wins; replacement charges byte delta,
not old+new size. Quota failure preserves old value. Get missing returns not_found.
Delete missing succeeds removed:false; existing returns true. Persist until explicit
overwrite/delete, including reconnect/reopen. No list-all, TTL, account-shared or
channel ACL expansion. This is generic encrypted application data, not a server
private Olm/Megolm session repository or a backup workflow.

## 6. Bounds, schema and transactional enforcement

| Resource | Hard limit |
|---|---|
| Registered devices | 16 per account, no automatic eviction |
| Encoded DeviceBundle | <=256 bytes, both identity keys exactly 32 bytes |
| PublicPrekey key bytes / active pool / upload batch | 32 bytes / 100 / 1..100 |
| Raw encoded DeviceRequest / ToDeviceRequest / OpaqueBlobRequest | 32 / 24 / 68 KiB |
| Full encoded Phase 1 response (excluding 12-byte header) | 1,048,576 bytes (<4,194,304 frame payload limit) |
| Ciphertext / pull / ack | 1..16,384 bytes / 1..16 items / 1..64 distinct IDs |
| Pending per recipient device | 256 messages AND 4,194,304 ciphertext bytes |
| Pending per recipient account | 2,048 messages AND 16,777,216 ciphertext bytes |
| Live send+claim receipts | 4,096 per initiating account |
| Fresh claims / sends per initiating account | 16 / 64 in each aligned 600,000 ms window, separate counters |
| Fresh claims per initiating account + target device | 2 in each aligned 3,600,000 ms window |
| Pending per initiating account + recipient device | 16 messages AND 262,144 ciphertext bytes |
| Blob namespace | 128 keys AND 1,048,576 ciphertext bytes per account/device |
| Blob aggregate | 512 keys AND 4,194,304 ciphertext bytes across account's devices |

Reject excess, never truncate requests. Serialize/byte-check ALL responses (including
lists, errors and receipt replay) before send. Every metadata string and counter
is bounded by the exact ID/algorithm/key/error rules above. All quotas are ANDs,
not interchangeable alternatives. Do not log opaque bodies or private material.

### 6.1. Durable initiating-account anti-abuse policy

Keep the public directory policy. Add ONLY this Phase 1 storage policy, not a
generic limiter/framework or a change to the separately owned session limiter.
All of one verified initiating account's devices, sessions and Storage connections
share these budgets; reconnect, another AUTH key, re-registration and database
reopen/restart MUST NOT reset them. Same-account/self-target operations also count.

- Operation kinds are `claim_prekey` and `send`, with separate account counters:
  respectively 16 and 64 fresh successful mutations per aligned 600,000 ms
  (10-minute) window. Each success costs exactly one of its kind; no borrowing.
- In addition, one initiating account may make at most 2 fresh successful claims
  against a particular target device per aligned 3,600,000 ms (one-hour) window,
  aggregated over ALL initiating devices. This is keyed by globally bound target
  device_id, not request/session/device of the claimant. A full 100-key pool cannot
  be exhausted quickly by one initiating account; two adjacent hour windows can
  still admit 4 claims across their boundary. No special trust/self exemption.
- For send fairness, admit at most 16 pending messages AND 262,144 ciphertext bytes
  from one initiating account to a particular recipient account/device, counting
  all its sender devices/sessions. This is an outstanding queue share, not a time
  bucket: ack releases that share; send/receipt expiry and reconnect do not.
  Refuse with quota_exceeded, never evict existing traffic or overwrite a receipt.
  An account cannot fill all 256 recipient-device slots even over many windows.

Time is nonnegative Unix milliseconds from the gateway's clock, checked for i64
overflow (internal on overflow; before-epoch wall time is treated as zero).
Under the initiating account lock compute
`effective_ms = max(wall_ms, budget_clock_ms)`, `window = effective_ms / 600000`
and `hour = effective_ms / 3600000` using integer division. When window exceeds
stored mutation_window, reset BOTH kind counters to zero; otherwise retain them.
There is no fractional refill or carry-over: capacity renews at aligned boundaries,
not by session age. Commit budget_clock_ms=effective_ms, mutation_window=window and
the incremented counters ONLY with a fresh successful send/claim. A backward clock
step cannot reduce effective time, reset a window or mint capacity; after a forward
jump followed by rollback, refill can stall until wall time catches up. A forward
jump may advance a window/receipt age once, not create repeated capacity on rollback.
Do not reset budget metadata on registration, migration reopen, replay or failure.

After actor/field authorization and validation, look up a retained receipt first:
identical replay returns the original result at exhausted budgets/receipt/queue
quotas, with NO counter change, key consumption, queue insertion or clock reset.
Different body returns conflict with no charge. For fresh operations preflight
target existence, key availability and ordinary storage/share/receipt quotas, then
check BOTH applicable temporal budgets; exhaustion returns rate_limited. Increment
only if the fresh mutation, receipt and all budget state commit together. All
failures (including unauthorized, malformed, not_found, prekey_exhausted, quota,
conflict, rate and internal/transaction abort) cost zero durable budget. They still
spend the existing session throttle when reached there. Ack, upload/count/list,
register and blob operations spend no durable mutation budget. Successful claim
consumption, send ack/deletion, receipt cleanup or key refill never refunds a
previous temporal charge. An expired eligible receipt's ID treated as a fresh
operation must pass and pay the current budgets again.

Bound state without a target-bucket table: add fixed metadata columns to the existing
lnex_accounts row. Store target_device_id and charged_hour on each existing bounded
send/claim receipt. Under the same account lock, count claim receipts matching
initiating account + claim_prekey + target_device_id + current hour, across ALL
actor devices. created_at uses effective_ms; seven-day receipt retention exceeds
the one-hour claim window, so current-hour successful charges cannot disappear
before this count. Cleanup uses that same effective clock, only in the fresh
successful initiating-account transaction; never independently purge current-hour
charge evidence. The existing 4,096 receipt cap bounds all target relationships;
failures/replays create none. Pending sender-share counts use existing queue rows.
Only account lock rows belonging to registered Phase 1 accounts (or an admitted
actor's successful first registration) may be created: unknown target UUIDs must
not allocate lock/budget rows. Resolve an existing registered target first, acquire
sorted existing account locks and revalidate it before mutation.

All counter checks, target-hour counting, sender-share counting, ordinary quotas,
receipt deduplication, key removal/queue insert and receipt creation share ONE
transaction and the section 6 locking discipline; budget refusal/abort leaves no
partial key, ordinal, queue item, receipt or budget charge. Storage owns these
checks even for direct callers. Handler's existing per-session limiter remains an
additional request/CPU throttle, not a substitute for durable admission.

Residual risk is explicit: aligned-window boundary bursts, long-duration targeted
draining, prekey exhaustion when victims do not refill, and attackers with multiple
Central accounts can still exhaust keys or recipient queue shares. Public directory
reads remain discoverable and failed requests are not durably charged; session
throttling alone does not make them reconnect-resistant. This is bounded per-account
mutation/fairness admission, NOT Sybil resistance, blocking, WoT or abuse elimination.

### 6.2. Existing backends and schema

Keep existing `Storage` + `Pool::Sqlite/Postgres` and SQLx. “Keep existing storage;
no extra additions” in MERGE_PLAN means no duplicate backend/service, NOT no schema
additions. Its `olm_sessions/megolm_sessions` sketch describes client private crypto
state, NOT server private-session tables. Add only public bundles/prekeys, durable
routing/receipts and opaque ciphertext. Phase 2 Olm integration, later Megolm,
verification, backups and SFrame are outside this contract.

`Storage::migrate_phase1(&self) -> anyhow::Result<()>` runs after existing migrations
in BOTH constructors, following imperative/idempotent CREATE TABLE/INDEX IF NOT
EXISTS conventions. Failure aborts startup; preserve old tables and rows. Tables:

- `lnex_accounts`: account_id PK, per-account transaction serialization/lock row;
  budget_clock_ms BIGINT NOT NULL DEFAULT 0, mutation_window BIGINT NOT NULL DEFAULT 0,
  claim_count BIGINT NOT NULL DEFAULT 0, send_count BIGINT NOT NULL DEFAULT 0,
  with nonnegative counts and window/clock values. These are account-wide, not
  per-device/session; add idempotently if the account table already exists.
- `lnex_devices`: device_id PK, account_id, identity_ed25519 bytes,
  identity_curve25519 bytes, highest_prekey_id BIGINT, next_ordinal BIGINT;
  account_id index. New next_ordinal starts 1, highest_prekey_id starts 0.
- `lnex_prekeys`: device_id + key_id composite PK, public_key bytes;
  UNIQUE(device_id,public_key) for active material; delete consumed.
- `lnex_to_device`: delivery_id PK, recipient account/device, ordinal BIGINT, sender
  account/device/key, algorithm, message_type, request_id, ciphertext bytes;
  UNIQUE(recipient_device_id,ordinal), UNIQUE(sender_account_id,sender_device_id,
  request_id); recipient account/device/ordinal index and recipient
  account/device/sender_account_id index for outstanding sender-share checks.
- `lnex_receipts`: actor account/device + kind(send/claim_prekey) + request_id PK,
  body_hash bytes, result bytes, created_at BIGINT, target_device_id TEXT NOT NULL,
  charged_hour BIGINT NOT NULL; actor/expiry and actor/kind/target_device_id/
  charged_hour indexes. New receipt created_at is effective_ms, charged_hour is
  effective_ms / 3600000; target is from the validated request. Link pending
  sends by sender identity/request_id, not cascading deletion of acked queue row.
- `lnex_blobs`: account_id + device_id + key composite PK, ciphertext bytes.

Use checked BIGINT-compatible counters, SQLite BLOB/PostgreSQL BYTEA, bound
parameters (existing `$1` syntax works on both), NOT NULL/uniqueness constraints
and account/queue indexes. Do not modify Hub or legacy e2ee_dm_messages storage.

Actor authorization/binding, all field/quota/budget validation, receipt lookup, ordinal
allocation and mutation MUST share one transaction. SQLite obtains a write reservation
BEFORE quota reads, e.g. an account lock-row write within that transaction;
PostgreSQL locks account rows with update/row locks. Conflict-safe create lock rows,
then lock affected accounts in lexical order (including lock-row insertion when
registration needs one): sender+recipient for send, claimant+
target for claim, same account once. ALL Phase 1 writers follow this discipline,
including ack/publish/delete; in-memory locks are insufficient across connections/
processes. Count actual DB state and checked deltas, not cached totals. Overflow
rejects without mutation. Bound retries on busy/serialization conflicts, otherwise
return internal after rollback. No partial receipt/key-consumption/queue insert.

## 7. Exact Task 2 / Task 3 interfaces

Task 2 appends section 2 messages and the two capability bool fields to existing
proto, which generates/re-exports all types through `crate::proto::*`. Prost oneof
modules are `device_request::Body`, `device_reply::Body`, `device_result::Outcome`,
`to_device_request::Body`, `to_device_reply::Body`, `to_device_result::Outcome`,
`opaque_blob_request::Body`, `opaque_blob_reply::Body`, `opaque_blob_result::Outcome`.
Variant names are PascalCase field names (Register, PublishPrekeys, Send, etc.).
Do not define duplicate serde DTOs or a competing generic response wrapper.
Prost bytes fields are `Vec<u8>`, strings String, uint32 u32, nested messages
Option<T>, oneof fields Option<module::Enum>. Phase1Error.code is generated i32.

Task 2 exports from `domain::storage::phase1`:
`Phase1Actor { pub account_id: String, pub device_id: String }` (Clone/Debug/PartialEq/Eq)
and `pub type Phase1Result<T> = std::result::Result<T, crate::proto::Phase1Error>`.
Actor is internal/trusted, never deserialized as network authority. Exact methods:

```rust
pub async fn migrate_phase1(&self) -> anyhow::Result<()>;
pub async fn phase1_device(&self, actor: &Phase1Actor, request: &DeviceRequest)
    -> Phase1Result<DeviceReply>;
pub async fn phase1_to_device(&self, actor: &Phase1Actor, request: &ToDeviceRequest)
    -> Phase1Result<ToDeviceReply>;
pub async fn phase1_blob(&self, actor: &Phase1Actor, request: &OpaqueBlobRequest)
    -> Phase1Result<OpaqueBlobReply>;
```

Storage independently validates actor, request, all authorization/quota invariants
and the account/target budgets and sender queue shares in section 6.1,
and registered actor (except register), so direct callers cannot bypass checks.
Map SQL failures to internal, preserve typed business errors. Storage methods do
not inspect session feature flags or write network bytes. The public pull method
also enforces full response byte budget using request_id and the result wrapper.

Task 3 exposes `gateway/src/handler/phase1/mod.rs` and dispatches exactly:

```rust
pub async fn handle<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    ctx: &mut crate::handler::Ctx<'_, S>, session_id: &str,
    pid: crate::proto::PacketId, payload: &[u8],
) -> anyhow::Result<()>;
```

Resolve admitted session and capability, then call existing
`state.rate_limiter.try_consume(session_id)` once per Phase 1 request before storage;
refusal yields rate_limited. This is the existing per-session/configured limiter,
not the persistent account budget; reconnect may reset its bucket but MUST NOT
reset Storage's independent durable section 6.1 admission. Retained receipt replay
still passes this session throttle while spending zero durable mutation budget. Derive
actor only from session. Use bounded decoding/correlation; application/storage
errors are paired protobuf results, not fatal run_session errors. Transport write
failures propagate. Storage checks the re-encoded typed request size, while the
handler additionally checks original raw payload length (including unknown fields).
Since Task 2 adds capability fields, it MUST also mechanically
update existing protobuf Session/ClientFeatures struct literals to false/default
so its unit is compilable; Task 3 enables actual server advertisement only after
dispatch is installed. No extra Session device field, async_trait, fake Storage,
inline test bodies or dependency additions.

See [implementation plan](../design/lnex-phase1-plan.md) for the
independently reviewable storage, integration and final-verification units.
