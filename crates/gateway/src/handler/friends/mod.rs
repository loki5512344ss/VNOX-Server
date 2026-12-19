#[path = "requests/decline.rs"]
mod decline;
#[path = "list.rs"]
mod list;
#[path = "manage.rs"]
mod manage;
#[path = "requests/requests.rs"]
mod requests;

use anyhow::Result;

use crate::proto::v5;

async fn send_err(
    outbound: &mut impl crate::net::outbound::MessageSink,
    code: v5::ErrorCode,
    msg: &str,
) -> Result<()> {
    outbound
        .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
            code: code as i32,
            message: msg.into(),
            retry_after_ms: 0,
            protocol_min: 0,
            protocol_max: 0,
        }))
        .await
}

pub use decline::handle_friend_decline;
pub use list::handle_friend_list;
pub use manage::{handle_block_list, handle_block_user, handle_friend_remove, handle_unblock_user};
pub use requests::{handle_friend_accept, handle_friend_request};

async fn notify_user(state: &crate::net::state::State, user: &str, event: &v5::FriendEvent) {
    let ids: Vec<_> = state
        .sessions
        .read()
        .await
        .values()
        .filter(|s| s.user_id == user)
        .map(|s| s.session_id.clone())
        .collect();
    for id in ids {
        let _ = state.broadcast.send(crate::net::state::BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(id),
            data: crate::net::outbound::ServerMessage::FriendEvent(event.clone()),
        });
    }
}
