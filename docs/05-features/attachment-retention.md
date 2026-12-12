# Attachment retention policy

Status: design, written before implementation. Extends
[chat-attachments.md](../02-protocol/chat-attachments.md), which currently
stores attachments durably with no automatic eviction.

## Decision

Channel attachments are kept for **30 days** from upload; the timer is set by the
server in UTC (`attachment.expires_at = accepted_at + 30*24h`). Read, fetch and
re-requests with the same idempotency key do not extend it. After `expires_at`
the API stops returning bytes immediately (`AttachmentResult.error =
"attachment expired"`) and a background sweeper deletes rows, bytes and derived
caches, retrying after errors with bounded lag.

Deleting the owning chat message also deletes its attachments immediately
(cascade), freeing quota at once. This is independent of the 30-day timer.

## Rationale

30 days matches the existing deleted-account/avatar backup rotation already
decided for Hub and keeps self-hosted disks bounded without a per-node tuning
step. Quotas (64 MiB per sender / 512 MiB global) stay as the hard ceiling;
retention is the soft, predictable one.

## Config

`[storage] attachment_retention_days = 30` (0 disables eviction and restores the
current behavior; default 30). The value is read at startup and stored in the DB
so a later config change does not retroactively expire old files.

## Client behavior

The client shows the remaining lifetime on hover for attachments older than
23 days and renders an inline "file expired" placeholder after expiry instead
of retrying forever. DM attachments follow a separate contract and are out of
scope here.
