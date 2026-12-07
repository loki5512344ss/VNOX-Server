use super::{ChannelKind, ChannelStore};
use anyhow::Result;
use vnox_storage::Storage;

/// Populate the gateway channel cache from persistent repositories.
pub trait ChannelCache {
    fn load_channels_to_cache(
        &self,
        channel_store: &ChannelStore,
    ) -> impl std::future::Future<Output = Result<()>> + Send;
}

impl ChannelCache for Storage {
    async fn load_channels_to_cache(&self, channel_store: &ChannelStore) -> Result<()> {
        let channels = self.list_channels().await?;
        for ch in channels {
            let kind = match ch.kind.as_str() {
                "voice" => ChannelKind::Voice,
                "text" => ChannelKind::Text,
                "category" => ChannelKind::Category,
                "forum" => ChannelKind::Forum,
                _ => anyhow::bail!("unsupported stored channel kind"),
            };
            if !crate::domain::channels::create(channel_store, &ch.id, &ch.name, kind, ch.guild_id)
                .await
            {
                // Bootstrap IDs already exist in the fresh cache; retain their stored names.
                crate::domain::channels::rename(channel_store, &ch.id, &ch.name).await;
            }
            crate::domain::channels::set_layout(channel_store, &ch.id, ch.parent_id, ch.position)
                .await;
        }
        Ok(())
    }
}
