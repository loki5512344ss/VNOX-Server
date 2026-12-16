use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Session {
    pub session_id: String,
    pub token: String,
    pub user_id: String,
    pub nickname: String,
    pub account_id: String,
    pub avatar_url: String,
    pub profile_issued_at: i64,
    /// Capabilities enabled for this connection by the v5 handshake.
    pub capabilities: Vec<crate::proto::v5::Capability>,
    /// Legacy post-SESSION feature report; kept for wire compatibility until removed.
    pub client_features: crate::proto::ClientFeatures,
    /// Viewed text channel; independent of the active voice room.
    pub channel_id: Option<String>,
    pub voice_channel_id: Option<String>,
}

pub type SessionStore = Arc<RwLock<HashMap<String, Session>>>;

pub fn new_store() -> SessionStore {
    Arc::new(RwLock::new(HashMap::new()))
}

pub async fn create(store: &SessionStore, user_id: String, nickname: String) -> Session {
    let s = Session {
        session_id: Uuid::new_v4().to_string(),
        token: Uuid::new_v4().to_string(),
        user_id: user_id.clone(),
        nickname,
        account_id: user_id.clone(),
        avatar_url: String::new(),
        profile_issued_at: 0,
        capabilities: Vec::new(),
        client_features: Default::default(),
        channel_id: None,
        voice_channel_id: None,
    };
    store.write().await.insert(s.session_id.clone(), s.clone());
    s
}

pub async fn get(store: &SessionStore, id: &str) -> Option<Session> {
    store.read().await.get(id).cloned()
}

pub async fn remove(store: &SessionStore, id: &str) {
    store.write().await.remove(id);
}

pub async fn get_session_id_by_user_id(store: &SessionStore, user_id: &str) -> Option<String> {
    store
        .read()
        .await
        .iter()
        .find(|(_, s)| s.user_id == user_id)
        .map(|(id, _)| id.clone())
}
