use anyhow::Result;
use tracing::warn;

use crate::{
    domain::session,
    net::state::{BroadcastMsg, State},
    proto::v5,
};

pub async fn handle_e2ee_key_exchange(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    msg: v5::ExchangeE2eeDmKey,
    state: &State,
) -> Result<()> {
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
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::Forbidden as i32,
                message: "blocked".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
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
        let data = crate::net::outbound::ServerMessage::E2eeDmKeyExchangeEvent(
            v5::E2eeDmKeyExchangeEvent {
                dm_id: msg.dm_id.clone(),
                e2ee_public_key: msg.e2ee_public_key.clone(),
            },
        );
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
            crate::net::outbound::ServerMessage::ExchangeE2eeDmKeyResult(
                v5::ExchangeE2eeDmKeyResult { dm_id: msg.dm_id },
            ),
        )
        .await?;
    Ok(())
}

pub async fn handle_e2ee_key_exchange_ack(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    msg: v5::AckE2eeDmKeyExchange,
    state: &State,
) -> Result<()> {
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
        let data = crate::net::outbound::ServerMessage::E2eeDmKeyExchangeAckEvent(
            v5::E2eeDmKeyExchangeAckEvent { dm_id: msg.dm_id },
        );
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(recipient_sid),
            data,
        });
    }

    outbound
        .send(
            crate::net::outbound::ServerMessage::AckE2eeDmKeyExchangeResult(
                v5::AckE2eeDmKeyExchangeResult {},
            ),
        )
        .await?;
    Ok(())
}
