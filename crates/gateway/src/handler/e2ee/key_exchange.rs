use anyhow::Result;
use prost::Message;
use tracing::warn;

use crate::{
    domain::session,
    net::state::{BroadcastMsg, State},
    proto::{self, E2eeDmKeyExchangeAckPayload, E2eeDmKeyExchangePayload, ErrorCode},
};

pub async fn handle_e2ee_key_exchange(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let msg = E2eeDmKeyExchangePayload::decode(payload)?;

    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;
    let my_id = sess.user_id.clone();
    drop(sess);

    let other_id = state
        .storage
        .get_dm_user_id(&msg.dm_id, &my_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("user not in DM"))?;

    if state.storage.is_blocked(&other_id, &my_id).await? {
        outbound
            .send(crate::net::outbound::ServerMessage::Error(
                proto::ErrorPayload {
                    code: ErrorCode::Blocked as u32,
                    message: "blocked".into(),
                },
            ))
            .await?;
        return Ok(());
    }

    {
        let mut keys = state.e2ee_keys.write().await;
        keys.insert(my_id.clone(), msg.e2ee_public_key.clone());
    }

    if let Some(recipient_sid) =
        session::get_session_id_by_user_id(&state.sessions, &other_id).await
    {
        let data =
            crate::net::outbound::ServerMessage::E2eeDmKeyExchange(E2eeDmKeyExchangePayload {
                dm_id: msg.dm_id.clone(),
                e2ee_public_key: msg.e2ee_public_key.clone(),
            });
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(recipient_sid),
            data,
        });
    } else {
        warn!("e2ee key exchange recipient offline: {}", &other_id[..8]);
    }

    outbound
        .send(
            crate::net::outbound::ServerMessage::E2eeDmKeyExchangeAccepted(
                E2eeDmKeyExchangeAckPayload { dm_id: msg.dm_id },
            ),
        )
        .await?;
    Ok(())
}

pub async fn handle_e2ee_key_exchange_ack(
    _outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let msg = E2eeDmKeyExchangeAckPayload::decode(payload)?;

    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;
    let my_id = sess.user_id.clone();
    drop(sess);

    let other_id = state
        .storage
        .get_dm_user_id(&msg.dm_id, &my_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("user not in DM"))?;

    if let Some(recipient_sid) =
        session::get_session_id_by_user_id(&state.sessions, &other_id).await
    {
        let data = crate::net::outbound::ServerMessage::E2eeDmKeyExchangeAck(
            E2eeDmKeyExchangeAckPayload { dm_id: msg.dm_id },
        );
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(recipient_sid),
            data,
        });
    }

    Ok(())
}
