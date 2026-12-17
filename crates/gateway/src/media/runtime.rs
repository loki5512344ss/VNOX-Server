//! Bounded authenticated signalling. No media packets or bearer auth endpoints.
use crate::{
    domain::{
        channels::{self, ChannelKind},
        permissions::Permissions,
        session,
    },
    handler::Ctx,
    net::state::{BroadcastMsg, State},
    proto::v5::{ControlMedia as MediaControl, MediaAction, MediaEvent},
};
use anyhow::{Result, bail};
use std::collections::{HashMap, HashSet};
use tokio::sync::Mutex;

pub const START: i32 = MediaAction::Start as i32;
pub const STOP: i32 = MediaAction::Stop as i32;
pub const WATCH: i32 = MediaAction::Watch as i32;
pub const UNWATCH: i32 = MediaAction::Unwatch as i32;
pub const OFFER: i32 = MediaAction::Offer as i32;
pub const ANSWER: i32 = MediaAction::Answer as i32;
pub const ICE: i32 = MediaAction::Ice as i32;
const MAX_VIEWERS: usize = 4;
const MAX_SHARES: usize = 128;

#[derive(Clone)]
struct Share {
    channel: String,
    owner: String,
    user: String,
    viewers: HashSet<String>,
    audio: bool,
    mic: bool,
}
#[derive(Default)]
pub struct Runtime {
    shares: Mutex<HashMap<String, Share>>,
    rates: Mutex<HashMap<String, SignalBudget>>,
}
struct SignalBudget {
    updated: std::time::Instant,
    tokens: f64,
}
impl SignalBudget {
    fn consume(&mut self) -> bool {
        let now = std::time::Instant::now();
        self.tokens =
            (self.tokens + now.duration_since(self.updated).as_secs_f64() * 20.0).min(64.0);
        self.updated = now;
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}
struct Route {
    target: String,
    event: MediaEvent,
}

impl Share {
    fn event(&self, action: i32, id: &str, sender: &str) -> MediaEvent {
        MediaEvent {
            action,
            channel_id: self.channel.clone(),
            share_id: id.into(),
            target_session_id: String::new(),
            body: String::new(),
            mline_index: 0,
            application_audio: self.audio,
            microphone: self.mic,
            sender_session_id: sender.into(),
            publisher_user_id: self.user.clone(),
        }
    }
}
impl Runtime {
    async fn apply(
        &self,
        sender: &str,
        user: &str,
        req: &MediaControl,
        members: &HashSet<String>,
    ) -> Result<Vec<Route>> {
        validate(req)?;
        let mut shares = self.shares.lock().await;
        if req.action == START {
            if shares.len() >= MAX_SHARES
                || shares.contains_key(&req.share_id)
                || shares.values().any(|share| share.owner == sender)
            {
                bail!("share already active or server capacity reached");
            }
            let share = Share {
                channel: req.channel_id.clone(),
                owner: sender.into(),
                user: user.into(),
                viewers: HashSet::new(),
                audio: req.application_audio,
                mic: req.microphone,
            };
            let routes = members
                .iter()
                .map(|target| Route {
                    target: target.clone(),
                    event: share.event(START, &req.share_id, sender),
                })
                .collect();
            shares.insert(req.share_id.clone(), share);
            return Ok(routes);
        }
        // WATCH with an empty share ID requests current announcements, not a subscription.
        if req.action == WATCH && req.share_id.is_empty() {
            return Ok(shares
                .iter()
                .filter(|(_, share)| share.channel == req.channel_id)
                .map(|(id, share)| Route {
                    target: sender.into(),
                    event: share.event(START, id, &share.owner),
                })
                .collect());
        }
        let share = shares
            .get_mut(&req.share_id)
            .ok_or_else(|| anyhow::anyhow!("unknown or expired share"))?;
        if share.channel != req.channel_id {
            bail!("share belongs to another voice channel");
        }
        let mut routes = Vec::new();
        match req.action {
            STOP => {
                if share.owner != sender {
                    bail!("only publisher may stop a share");
                }
                for target in members {
                    routes.push(Route {
                        target: target.clone(),
                        event: share.event(STOP, &req.share_id, sender),
                    });
                }
                shares.remove(&req.share_id);
            }
            WATCH => {
                if share.owner == sender || !members.contains(&share.owner) {
                    bail!("publisher unavailable or self subscription");
                }
                if !share.viewers.contains(sender) && share.viewers.len() >= MAX_VIEWERS {
                    bail!("share viewer limit reached");
                }
                if share.viewers.insert(sender.into()) {
                    routes.push(Route {
                        target: share.owner.clone(),
                        event: share.event(WATCH, &req.share_id, sender),
                    });
                }
                routes.push(Route {
                    target: sender.into(),
                    event: share.event(WATCH, &req.share_id, &share.owner),
                });
            }
            UNWATCH => {
                if !share.viewers.remove(sender) {
                    bail!("subscription not active");
                }
                routes.push(Route {
                    target: share.owner.clone(),
                    event: share.event(UNWATCH, &req.share_id, sender),
                });
                routes.push(Route {
                    target: sender.into(),
                    event: share.event(UNWATCH, &req.share_id, &share.owner),
                });
            }
            OFFER | ANSWER | ICE => {
                let target = req.target_session_id.as_str();
                if target == sender || !members.contains(target) {
                    bail!("target is not a voice peer");
                }
                let publisher_to_viewer = share.owner == sender && share.viewers.contains(target);
                let viewer_to_publisher = share.owner == target && share.viewers.contains(sender);
                if !(publisher_to_viewer || viewer_to_publisher)
                    || req.action == OFFER && !publisher_to_viewer
                    || req.action == ANSWER && !viewer_to_publisher
                {
                    bail!("signal is not authorized for this subscription");
                }
                let mut event = share.event(req.action, &req.share_id, sender);
                event.target_session_id = target.into();
                event.body = req.body.clone();
                event.mline_index = req.mline_index;
                routes.push(Route {
                    target: target.into(),
                    event,
                });
            }
            _ => bail!("unknown media action"),
        }
        Ok(routes)
    }

    /// Revoke all publishing/viewing rights for a leaving or disconnected session.
    pub async fn revoke(&self, state: &State, leaving: &str) {
        self.rates.lock().await.remove(leaving);
        let channels = state.channels.read().await;
        let mut shares = self.shares.lock().await;
        let mut routes = Vec::new();
        shares.retain(|id, share| {
            if share.owner == leaving {
                let mut targets = share.viewers.clone();
                targets.insert(leaving.to_owned());
                if let Some(channel) = channels.get(&share.channel) {
                    targets.extend(channel.members.iter().cloned());
                }
                for target in targets {
                    routes.push(Route {
                        target,
                        event: share.event(STOP, id, leaving),
                    });
                }
                false
            } else {
                if share.viewers.remove(leaving) {
                    routes.push(Route {
                        target: share.owner.clone(),
                        event: share.event(UNWATCH, id, leaving),
                    });
                    routes.push(Route {
                        target: leaving.to_owned(),
                        event: share.event(UNWATCH, id, &share.owner),
                    });
                }
                true
            }
        });
        drop(shares);
        send(state, routes);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/media/media.rs"]
mod tests;

#[path = "livekit/mod.rs"]
pub mod livekit;

#[path = "signalling/validation.rs"]
mod validation;
use validation::{send, validate};

#[path = "signalling/control.rs"]
mod control;
pub use control::{handle, may_deliver};
