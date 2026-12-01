# LNEx Phase 1 — final verification

Date: December 1, 2026. Authority: [Phase 1 contract](lnex-phase1.md);
handoff: [implementation plan, Task 4](../design/lnex-phase1-plan.md).

## Outcome and tested tree

**Fresh final-tree command gate passed: 263 tests passed, 0 failed, 1 ignored.**
Formatting, all-target Clippy, whitespace, Buf CLI lint, descriptor consistency
and a separate targeted Buf LSP probe passed. These results are bounded evidence,
not an assertion that every coverage sentence in the plan has been demonstrated.

Repository: `VNOX-Server`; branch: `feat/lnex-phase1-devices`;
HEAD/base: `556cb0feb99f5bbdc8900979af8a0d15436f36f7`. The feature remains
uncommitted. Branch and HEAD were unchanged during validation. All source,
tests, schemas, Cargo files and other non-documentation files were fingerprinted
before testing and checked again afterward; no such file changed. Only this report,
its protocol-index link and two supported Task 4 checkboxes were written by the
validator in the repository.

Non-documentation tree SHA-256:
`040cfce86d44c30d8a60747d85e3c8c7907a6ce9ff9465a75052d6b10ddc5213`.
This is SHA-256 of the compact, sorted-key JSON map of relative paths to file
SHA-256 values for tracked and nonignored untracked files, excluding `docs/`.
The exact baseline map is retained in the evidence directory below.

## Fresh commands and execution counts

All commands ran from the server repository, after the final source-fix wave.
Combined stdout/stderr was captured through `tee` with `set -o pipefail`;
each command and `tee` exit was captured immediately from `PIPESTATUS`.
Every command below and every associated `tee` exited **0**. Empty successful
format/lint logs are supported by status files, not inferred to mean success.

Evidence prefix: `/tmp/opencode/vnox-phase1-final-` (local validation artifacts,
not committed files). Each table stem has `.log` and `.status` files.

| Exact command | Result | Evidence stem |
|---|---|---|
| `cargo test --workspace` | 263 passed; 0 failed; 1 ignored; 0 filtered; 26 result summaries, including zero-test binaries/doc-tests | `tests` |
| `cargo fmt --check` | No formatting diagnostics | `fmt` |
| `cargo clippy --all-targets -- -D warnings` | Completed without warnings/errors | `clippy` |
| `git diff --check` | No tracked-diff whitespace errors; repeated after documentation writes | `diff-check` |
| `/home/loki/.local/share/zed/extensions/work/proto/buf-v1.75.0/buf lint protocol --error-format=text` | No diagnostics | `buf` |
| `python3 /tmp/opencode/vnox-phase1-final-schema-check.py` | Installed protoc 36.1 compiled actual, contract and base descriptors; consistency assertions passed | `schema` |
| `python3 /tmp/opencode/vnox-phase1-buf-lsp-probe.py` | Actual Buf LSP 1.75.0 published zero final diagnostics for both schemas | `buf-lsp` |

Counts were parsed from the fresh test log, not copied from earlier reports:

| Executed target | Passed | Ignored |
|---|---:|---:|
| Gateway library unit tests | 81 | 0 |
| `phase1_dispatch` | 8 | 0 |
| `phase1_handlers` | 14 | 0 |
| `phase1_protocol` | 7 | 0 |
| `phase1_replay_robustness` | 3 | 0 |
| `phase1_storage` | 19 | 0 |
| `phase1_storage_concurrency` | 14 | 1 |
| `tls_listener` | 9 | 0 |
| Hub library and integration targets combined | 88 | 0 |
| Voice-node library | 20 | 0 |
| **Workspace total** | **263** | **1** |

All six Phase 1 integration targets executed: **65 passed, 1 ignored**.
The 81 gateway unit tests include
`aligned_windows_and_clock_rollback` and
`precommit_future_drop_rolls_back_private_send_and_claim_transactions`.
All five `net::handshake::tests` passed, including signed-channel binding,
cross-connection replay rejection, old-version rejection and account-based session
capability. All nine actual TLS listener tests passed, including full admission,
TLS 1.3/ALPN enforcement, TLS 1.2 rejection and invalid account/binding rejection.
Gateway main, Hub main, serverd, voice-node main and three doc-test targets each
reported zero tests; they are not counted as additional executed assertions.

## Implementation and review scope

The implemented scope is additive v4 public device bundles and one-time prekeys,
durable per-device send/pull/ack, retained send/claim receipts, private-device opaque
blobs, durable account/target mutation budgets and pending-sender shares. Handler
identity derives from admitted sessions; the capability uses optional Session tag 9
and ClientFeatures tag 4, with six IDs at `0x0250..0x0255`. The existing protobuf,
TLS admission and voice transport remain in place. This is server infrastructure,
not client Olm/Megolm, peer verification, cross-signing, backups or voice E2EE.

The independent source/security review is recorded in
`/tmp/opencode/vnox-phase1-final-review.md`, with the final appended disposition
superseding its historical open-minor section: **0 outstanding findings and
0 blockers**, with explicit limitations. The final fix is described in
`/tmp/opencode/vnox-phase1-final-fix-report.md`. This validator consumed that review
and reran the command gate; it does not misrepresent the reviewer's source audit as
a second complete validator security audit.

Fresh schema checks compared all **36 new message descriptors and one enum**
against the authoritative contract. After removing only the two capability fields,
all legacy message/enum descriptors match the base; `voice.proto` is byte-identical
to base. The temporary current-tree checker was used because the older contract
checker was a preimplementation allocation/proposal check, not a final-tree check.
No source tests or contract assertions were weakened.

Focused backend inspection confirmed shared bound-query transaction helpers,
SQLite `BEGIN IMMEDIATE`, sorted/deduplicated existing-account row updates for
PostgreSQL, shared schema with BLOB/BYTEA adaptation and idempotent account-column
upgrades. This supports source parity only, not live PostgreSQL certification.
The fresh SQLite suites exercise real storage, independent-pool races, reopen,
retained replay, quotas/budgets, identity isolation and injected rollback scenarios.

The pre-documentation changed/untracked inventory contained 52 files. New production
Phase 1 modules remain below the plan's 350-line guidance; the largest is
`gateway/src/domain/storage/phase1/queue.rs` at 244 lines. Previously identified
independent `voice-node/build.rs` and rate-limit test-fixture changes were preserved.
No Cargo manifest/lockfile differs from base; no dependencies were added/installed.
No `docs/superpowers/` directory exists. An explicit scan covers trailing whitespace
and final newlines in changed/untracked source/docs, beyond `git diff --check`.

## Exact limitations

- **Live PostgreSQL was unavailable and was not run.** The single ignored test is
  `postgres::isolated_postgres_storage_and_connection_race`, opt-in via
  `VNOX_PHASE1_TEST_POSTGRES_URL` for an explicitly supplied disposable database.
  An ignored test is not a pass. No production database was accessed or provisioned.
- Drop coverage is **actual private send/claim mutation helpers inside the native
  transaction, followed by deterministic future drop before commit**, with complete
  affected-state comparison and reopen. It is not cancellation of a full public
  Storage call at arbitrary await points, process kill/power loss, or cancellation
  during commit; the cancelled private path does not run the public wrapper's final
  response checks. Cleanup followed by late abort is separately exercised through
  public Storage. Commit-time cancellation may leave the caller uncertain whether
  the atomic operation committed; retained same-ID replay is recovery, not a
  guarantee of non-commit.
- Real handler/dispatch reconnect tests use duplex streams and reopened SQLite;
  the separate TLS suite is not a claim of a complete Phase 1 TLS-client journey.
- Stored-reply validation rejects tested invalid variants/metadata; it does not
  cryptographically authenticate semantically valid fabricated database contents.
- Bounded per-account admission is not Sybil resistance or elimination of
  long-duration abuse, aligned-window bursts or prekey exhaustion without refill.
- **Live rust-analyzer diagnostics were not queried by this validator**; the
  controller owns live editor readback. Buf CLI is not editor LSP. The separate
  fresh Buf JSON-RPC probe validates the installed server against disk files, not
  an already-open editor buffer's refreshed UI.

Machine-readable evidence also includes `test-totals.json`, `baseline.json`,
`tree-pre-docs.json` and `tree-preservation.json` under the same evidence prefix.
The final handoff is appended to
`/tmp/opencode/vnox-phase1-final-validation-report.md`.
