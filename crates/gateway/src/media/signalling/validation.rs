use super::{
    ANSWER, BroadcastMsg, ICE, MediaControl, OFFER, PacketId, Result, Route, START, STOP, State,
    UNWATCH, WATCH, bail, encode_packet, to_payload,
};

pub(super) fn validate(req: &MediaControl) -> Result<()> {
    if req.channel_id.is_empty() || req.channel_id.len() > 128 || req.target_session_id.len() > 64 {
        bail!("invalid media scope");
    }
    if !(req.action == WATCH && req.share_id.is_empty())
        && uuid::Uuid::parse_str(&req.share_id).is_err()
    {
        bail!("share ID must be a UUID");
    }
    match req.action {
        OFFER | ANSWER if req.body.is_empty() || req.body.len() > 65_536 => {
            bail!("SDP size out of bounds")
        }
        ICE if req.body.len() > 2048 || req.mline_index > 2 => bail!("ICE candidate out of bounds"),
        START | STOP | WATCH | UNWATCH
            if !req.body.is_empty() || !req.target_session_id.is_empty() =>
        {
            bail!("unexpected media control data")
        }
        START..=ICE => {}
        _ => bail!("unknown media action"),
    }
    Ok(())
}

pub(super) fn send(state: &State, routes: Vec<Route>) {
    for route in routes {
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(route.target),
            data: encode_packet(PacketId::MediaEvent, 0, &to_payload(&route.event)),
        });
    }
}
