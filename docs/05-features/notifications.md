# Notifications (design)

Status: design, written before implementation. Covers desktop client
notifications for chat, DM, mentions, friend requests and invites.

## Sources

All notifications are derived server-side from existing packets; no new
server push channel is introduced in v4:

- channel message with mention of the local account → `CHAT_MESSAGE` with mention flag
- DM → `DM_MESSAGE`
- friend request → existing friend-request packet
- invite → existing invite packet

The gateway marks mention (`@handle` or `@everyone` in a channel the session
has joined) in the existing message broadcast; clients render a badge and
optionally a system notification.

## Client policy

- System notifications only for: DMs, direct mentions, friend requests, invites.
  Plain channel messages never raise a system toast; they only bump the
  unread badge.
- Grouping: multiple messages from the same channel within 5 seconds collapse
  into one notification ("3 new messages in #general").
- Focus: no notification sounds/toasts while the window is focused and the
  relevant conversation is open; badge still updates.
- Settings: master switch, per-kind switches (DM / mentions / friend requests /
  invites), sound on/off, "do not disturb" schedule (local, client-side).
- Persistence: notification settings in the local profile; unread badges are
  derived from server read-receipt state, not stored client-side.

## Out of scope

Mobile push (no mobile client yet), cross-device notification sync, e-mail
notifications.
