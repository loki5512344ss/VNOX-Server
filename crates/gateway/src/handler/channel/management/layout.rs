//! One-level category layout. Call validation while holding the access mutation guard.
use crate::{
    domain::channels::{self, ChannelKind},
    net::state::State,
};

pub(super) async fn validate(
    state: &State,
    id: &str,
    kind: &ChannelKind,
    guild: Option<&str>,
    parent: Option<&str>,
    position: i32,
) -> Result<(), &'static str> {
    if !(0..=1_000_000).contains(&position) {
        return Err("position must be between 0 and 1000000");
    }
    if kind == &ChannelKind::Category && parent.is_some() {
        return Err("categories must be at root");
    }
    if let Some(parent) = parent {
        if parent == id {
            return Err("channel cannot be its own parent");
        }
        let Some(category) = channels::get_channel(&state.channels, parent).await else {
            return Err("parent category not found");
        };
        if category.kind != ChannelKind::Category || category.guild_id.as_deref() != guild {
            return Err("parent must be a category in the same server or guild scope");
        }
    }
    Ok(())
}
