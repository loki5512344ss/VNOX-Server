//! Durable node presentation, category layout and transactional forum posts.
use super::{Pool, Storage, now_ms};
use crate::proto::{ChatMessagePayload, ForumPost, ForumTopic, MemberInfo};
use anyhow::{Context, Result, ensure};

macro_rules! db {
    ($storage:expr, $pool:ident, $body:block) => {
        match &$storage.pool {
            Pool::Sqlite($pool) => $body,
            Pool::Postgres($pool) => $body,
        }
    };
}

macro_rules! validate_layout {
    ($tx:ident,$id:expr,$parent:expr) => {{
        let (kind,scope):(String,Option<String>)=sqlx::query_as("SELECT kind,guild_id FROM channels WHERE id=$1").bind($id).fetch_one(&mut *$tx).await?;
        if let Some(parent)=$parent {
            ensure!(kind!="category", "categories cannot be nested");
            let target:Option<(String,Option<String>)>=sqlx::query_as("SELECT kind,guild_id FROM channels WHERE id=$1").bind(parent).fetch_optional(&mut *$tx).await?;
            ensure!(target.is_some_and(|(kind,parent_scope)|kind=="category" && parent_scope==scope), "category must exist in the same scope");
        }
    }};
}

#[derive(sqlx::FromRow)]
struct TopicRow {
    topic_id: String,
    channel_id: String,
    title: String,
    author_user_id: String,
    author_account_id: String,
    author_nickname: String,
    author_avatar_url: String,
    created_at: i64,
    updated_at: i64,
    reply_count: i64,
}
impl TopicRow {
    fn wire(self) -> ForumTopic {
        ForumTopic {
            topic_id: self.topic_id,
            channel_id: self.channel_id,
            title: self.title,
            author: Some(MemberInfo {
                user_id: self.author_user_id,
                account_id: self.author_account_id,
                nickname: self.author_nickname,
                avatar_url: self.author_avatar_url,
                in_voice: false,
            }),
            created_at: self.created_at,
            updated_at: self.updated_at,
            reply_count: u32::try_from(self.reply_count).unwrap_or(u32::MAX),
        }
    }
}
#[derive(sqlx::FromRow)]
struct PostRow {
    id: String,
    channel_id: String,
    sender_id: String,
    content: String,
    timestamp: i64,
    reply_to: Option<String>,
    topic_id: String,
    post_index: i64,
    author_account_id: String,
    author_nickname: String,
    author_avatar_url: String,
}
impl PostRow {
    fn same_request(&self, channel: &str, topic: &str, body: &str, author: &MemberInfo) -> bool {
        self.channel_id == channel
            && self.topic_id == topic
            && self.content == body
            && self.sender_id == author.user_id
            && self.author_account_id == author.account_id
    }
    fn wire(self) -> ForumPost {
        ForumPost {
            topic_id: self.topic_id,
            ordinal: u64::try_from(self.post_index).unwrap_or_default(),
            author: Some(MemberInfo {
                user_id: self.sender_id.clone(),
                account_id: self.author_account_id,
                nickname: self.author_nickname,
                avatar_url: self.author_avatar_url,
                in_voice: false,
            }),
            message: Some(ChatMessagePayload {
                message_id: self.id,
                channel_id: self.channel_id,
                sender_id: self.sender_id,
                content: self.content,
                timestamp: self.timestamp,
                reply_to: self.reply_to,
                edited: false,
            }),
        }
    }
}
macro_rules! topic_sql { ($tail:literal) => { concat!("SELECT topic_id,channel_id,title,author_user_id,author_account_id,author_nickname,author_avatar_url,created_at,updated_at,reply_count FROM forum_topics", $tail) }; }
macro_rules! post_sql { ($tail:literal) => { concat!("SELECT m.id,m.channel_id,m.sender_id,m.content,m.timestamp,m.reply_to,p.topic_id,p.post_index,p.author_account_id,p.author_nickname,p.author_avatar_url FROM forum_posts p JOIN messages m ON m.id=p.message_id JOIN forum_topics t ON t.topic_id=p.topic_id AND t.channel_id=m.channel_id", $tail) }; }
fn validate_post(
    topic: &str,
    message: &str,
    channel: &str,
    body: &str,
    author: &MemberInfo,
) -> Result<()> {
    for id in [topic, message] {
        ensure!(
            uuid::Uuid::parse_str(id).is_ok_and(|v| !v.is_nil() && v.to_string() == id),
            "forum identifiers must be canonical UUIDs"
        );
    }
    ensure!(
        !channel.is_empty() && channel.len() <= 128,
        "invalid forum channel"
    );
    ensure!(
        !body.trim().is_empty() && body.len() <= 64 * 1024 && body.chars().count() <= 16_000,
        "forum post must contain 1–16000 characters within 64 KiB"
    );
    ensure!(
        !author.user_id.is_empty()
            && author.user_id.len() <= 128
            && !author.account_id.is_empty()
            && author.account_id.len() <= 128,
        "authenticated forum author required"
    );
    Ok(())
}
impl Storage {
    pub async fn migrate_node_features(&self) -> Result<()> {
        let schema = "CREATE TABLE IF NOT EXISTS node_settings (singleton INTEGER PRIMARY KEY CHECK(singleton=1),display_name TEXT NOT NULL,description TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS channel_layout (channel_id TEXT PRIMARY KEY REFERENCES channels(id) ON DELETE CASCADE,parent_id TEXT REFERENCES channels(id) ON DELETE SET NULL,position INTEGER NOT NULL DEFAULT 0);
        CREATE INDEX IF NOT EXISTS idx_channel_layout_parent ON channel_layout(parent_id,position);
        CREATE TABLE IF NOT EXISTS forum_topics (topic_id TEXT PRIMARY KEY,channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE RESTRICT,title TEXT NOT NULL,author_user_id TEXT NOT NULL,author_account_id TEXT NOT NULL,author_nickname TEXT NOT NULL,author_avatar_url TEXT NOT NULL,created_at BIGINT NOT NULL,updated_at BIGINT NOT NULL,reply_count BIGINT NOT NULL DEFAULT 0 CHECK(reply_count>=0));
        CREATE INDEX IF NOT EXISTS idx_forum_topics_channel ON forum_topics(channel_id,updated_at,topic_id);
        CREATE TABLE IF NOT EXISTS forum_posts (message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE RESTRICT,topic_id TEXT NOT NULL REFERENCES forum_topics(topic_id) ON DELETE RESTRICT,post_index BIGINT NOT NULL CHECK(post_index>=0),author_account_id TEXT NOT NULL,author_nickname TEXT NOT NULL,author_avatar_url TEXT NOT NULL,UNIQUE(topic_id,post_index));
        CREATE INDEX IF NOT EXISTS idx_forum_posts_topic ON forum_posts(topic_id,post_index);";
        db!(self, pool, {
            sqlx::raw_sql(schema).execute(pool).await?;
        });
        Ok(())
    }
    pub async fn load_node_settings(&self) -> Result<Option<(String, String)>> {
        db!(self, pool, {
            Ok(sqlx::query_as(
                "SELECT display_name,description FROM node_settings WHERE singleton=1",
            )
            .fetch_optional(pool)
            .await?)
        })
    }
    pub async fn save_node_settings(&self, name: &str, description: &str) -> Result<()> {
        ensure!(
            !name.trim().is_empty()
                && name.chars().count() <= 100
                && !name.chars().any(char::is_control),
            "invalid node name"
        );
        ensure!(
            description.chars().count() <= 2000,
            "node description is too long"
        );
        db!(self, pool, {
            sqlx::query("INSERT INTO node_settings(singleton,display_name,description) VALUES(1,$1,$2) ON CONFLICT(singleton) DO UPDATE SET display_name=excluded.display_name,description=excluded.description").bind(name).bind(description).execute(pool).await?;
        });
        Ok(())
    }
    pub async fn set_channel_layout(
        &self,
        id: &str,
        parent: Option<&str>,
        position: i32,
    ) -> Result<()> {
        ensure!(
            position >= 0 && parent != Some(id),
            "invalid channel layout"
        );
        db!(self, pool, {
            let mut tx = pool.begin().await?;
            // Built-in channels predate persistent channel rows; materialize only these IDs.
            if ["general", "voice"].contains(&id) {
                sqlx::query("INSERT INTO channels(id,name,kind,guild_id,created_at) VALUES($1,$1,$2,NULL,$3) ON CONFLICT(id) DO NOTHING")
                    .bind(id).bind(if id=="voice" {"voice"} else {"text"}).bind(now_ms()).execute(&mut *tx).await?;
            }
            let (kind, scope): (String, Option<String>) =
                sqlx::query_as("SELECT kind,guild_id FROM channels WHERE id=$1")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
            if let Some(parent) = parent {
                ensure!(kind != "category", "categories cannot be nested");
                let target: Option<(String, Option<String>)> =
                    sqlx::query_as("SELECT kind,guild_id FROM channels WHERE id=$1")
                        .bind(parent)
                        .fetch_optional(&mut *tx)
                        .await?;
                ensure!(
                    target.is_some_and(
                        |(kind, parent_scope)| kind == "category" && parent_scope == scope
                    ),
                    "category must exist in the same scope"
                );
            }
            sqlx::query("INSERT INTO channel_layout(channel_id,parent_id,position) VALUES($1,$2,$3) ON CONFLICT(channel_id) DO UPDATE SET parent_id=excluded.parent_id,position=excluded.position")
                .bind(id).bind(parent).bind(position).execute(&mut *tx).await?;
            tx.commit().await?;
        });
        Ok(())
    }
    /// Commit a channel and its layout together; a rejected parent cannot leave an orphan.
    pub async fn create_channel_with_layout(
        &self,
        id: &str,
        name: &str,
        kind: &str,
        guild: Option<&str>,
        parent: Option<&str>,
        position: i32,
    ) -> Result<bool> {
        ensure!(
            position >= 0 && parent != Some(id),
            "invalid channel layout"
        );
        db!(self, pool, {
            let mut tx = pool.begin().await?;
            let inserted=sqlx::query("INSERT INTO channels(id,name,kind,guild_id,created_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(id) DO NOTHING")
                .bind(id).bind(name).bind(kind).bind(guild).bind(now_ms()).execute(&mut *tx).await?.rows_affected()>0;
            if !inserted {
                tx.commit().await?;
                return Ok(false);
            }
            validate_layout!(tx, id, parent);
            sqlx::query(
                "INSERT INTO channel_layout(channel_id,parent_id,position) VALUES($1,$2,$3)",
            )
            .bind(id)
            .bind(parent)
            .bind(position)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(true)
        })
    }
    /// Rename/move is one transaction, including legacy bootstrap-row materialization.
    pub async fn update_channel_with_layout(
        &self,
        id: &str,
        name: &str,
        parent: Option<&str>,
        position: i32,
    ) -> Result<bool> {
        ensure!(
            position >= 0 && parent != Some(id),
            "invalid channel layout"
        );
        db!(self, pool, {
            let mut tx = pool.begin().await?;
            if ["general", "voice"].contains(&id) {
                sqlx::query("INSERT INTO channels(id,name,kind,guild_id,created_at) VALUES($1,$2,$3,NULL,$4) ON CONFLICT(id) DO NOTHING")
                    .bind(id).bind(name).bind(if id=="voice" {"voice"} else {"text"}).bind(now_ms()).execute(&mut *tx).await?;
            }
            let changed = sqlx::query("UPDATE channels SET name=$1 WHERE id=$2")
                .bind(name)
                .bind(id)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                > 0;
            if !changed {
                tx.commit().await?;
                return Ok(false);
            }
            validate_layout!(tx, id, parent);
            sqlx::query("INSERT INTO channel_layout(channel_id,parent_id,position) VALUES($1,$2,$3) ON CONFLICT(channel_id) DO UPDATE SET parent_id=excluded.parent_id,position=excluded.position")
                .bind(id).bind(parent).bind(position).execute(&mut *tx).await?;
            tx.commit().await?;
            Ok(true)
        })
    }
    pub async fn forum_has_topics(&self, channel: &str) -> Result<bool> {
        db!(self, pool, {
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM forum_topics WHERE channel_id=$1)",
            )
            .bind(channel)
            .fetch_one(pool)
            .await?)
        })
    }
    pub async fn guild_has_forum_topics(&self, guild: &str) -> Result<bool> {
        db!(self, pool, {
            Ok(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM forum_topics t JOIN channels c ON c.id=t.channel_id WHERE c.guild_id=$1)").bind(guild).fetch_one(pool).await?)
        })
    }
    pub async fn forum_list(
        &self,
        channel: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ForumTopic>> {
        db!(self, pool, {
            let query = topic_sql!(
                " WHERE channel_id=$1 ORDER BY updated_at DESC,topic_id LIMIT $2 OFFSET $3"
            );
            Ok(sqlx::query_as::<_, TopicRow>(query)
                .bind(channel)
                .bind(i64::from(limit.min(101)))
                .bind(i64::from(offset))
                .fetch_all(pool)
                .await?
                .into_iter()
                .map(TopicRow::wire)
                .collect())
        })
    }
    pub async fn forum_topic(&self, channel: &str, topic: &str) -> Result<Option<ForumTopic>> {
        db!(self, pool, {
            let query = topic_sql!(" WHERE channel_id=$1 AND topic_id=$2");
            Ok(sqlx::query_as::<_, TopicRow>(query)
                .bind(channel)
                .bind(topic)
                .fetch_optional(pool)
                .await?
                .map(TopicRow::wire))
        })
    }
    pub async fn forum_posts(
        &self,
        channel: &str,
        topic: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ForumPost>> {
        db!(self, pool, {
            let query = post_sql!(
                " WHERE m.channel_id=$1 AND p.topic_id=$2 ORDER BY p.post_index LIMIT $3 OFFSET $4"
            );
            Ok(sqlx::query_as::<_, PostRow>(query)
                .bind(channel)
                .bind(topic)
                .bind(i64::from(limit.min(101)))
                .bind(i64::from(offset))
                .fetch_all(pool)
                .await?
                .into_iter()
                .map(PostRow::wire)
                .collect())
        })
    }
    pub async fn forum_create(
        &self,
        topic_id: &str,
        message_id: &str,
        channel: &str,
        title: &str,
        content: &str,
        author: &MemberInfo,
    ) -> Result<(ForumTopic, ForumPost)> {
        validate_post(topic_id, message_id, channel, content, author)?;
        ensure!(
            !title.trim().is_empty()
                && title.chars().count() <= 160
                && !title.chars().any(char::is_control),
            "invalid forum topic title"
        );
        db!(self, pool, {
            let mut tx = pool.begin().await?;
            let time = now_ms();
            let inserted=sqlx::query("INSERT INTO forum_topics(topic_id,channel_id,title,author_user_id,author_account_id,author_nickname,author_avatar_url,created_at,updated_at,reply_count) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$8,0) ON CONFLICT(topic_id) DO NOTHING")
                .bind(topic_id).bind(channel).bind(title).bind(&author.user_id).bind(&author.account_id).bind(&author.nickname).bind(&author.avatar_url).bind(time).execute(&mut *tx).await?.rows_affected()>0;
            if !inserted {
                let tq = topic_sql!(" WHERE topic_id=$1");
                let topic = sqlx::query_as::<_, TopicRow>(tq)
                    .bind(topic_id)
                    .fetch_one(&mut *tx)
                    .await?;
                let pq = post_sql!(" WHERE p.topic_id=$1 AND p.post_index=0");
                let post = sqlx::query_as::<_, PostRow>(pq)
                    .bind(topic_id)
                    .fetch_one(&mut *tx)
                    .await?;
                ensure!(
                    topic.channel_id == channel
                        && topic.title == title
                        && post.id == message_id
                        && post.same_request(channel, topic_id, content, author),
                    "forum topic identifier conflict"
                );
                tx.commit().await?;
                return Ok((topic.wire(), post.wire()));
            }
            // Never adopt an existing chat message ID into a forum: conflict rolls back topic too.
            sqlx::query("INSERT INTO messages(id,channel_id,sender_id,content,timestamp,reply_to) VALUES($1,$2,$3,$4,$5,NULL)").bind(message_id).bind(channel).bind(&author.user_id).bind(content).bind(time).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO forum_posts(message_id,topic_id,post_index,author_account_id,author_nickname,author_avatar_url) VALUES($1,$2,0,$3,$4,$5)").bind(message_id).bind(topic_id).bind(&author.account_id).bind(&author.nickname).bind(&author.avatar_url).execute(&mut *tx).await?;
            let tq = topic_sql!(" WHERE topic_id=$1");
            let pq = post_sql!(" WHERE p.message_id=$1");
            let topic = sqlx::query_as::<_, TopicRow>(tq)
                .bind(topic_id)
                .fetch_one(&mut *tx)
                .await?;
            let post = sqlx::query_as::<_, PostRow>(pq)
                .bind(message_id)
                .fetch_one(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok((topic.wire(), post.wire()))
        })
    }
    pub async fn forum_reply(
        &self,
        message_id: &str,
        channel: &str,
        topic_id: &str,
        content: &str,
        author: &MemberInfo,
    ) -> Result<(ForumTopic, ForumPost)> {
        validate_post(topic_id, message_id, channel, content, author)?;
        db!(self, pool, {
            let mut tx = pool.begin().await?;
            // Acquire the writer/row lock before reading idempotency state; increments cannot race.
            let query = "UPDATE forum_topics SET updated_at=updated_at WHERE channel_id=$1 AND topic_id=$2 RETURNING topic_id,channel_id,title,author_user_id,author_account_id,author_nickname,author_avatar_url,created_at,updated_at,reply_count";
            let topic = sqlx::query_as::<_, TopicRow>(query)
                .bind(channel)
                .bind(topic_id)
                .fetch_optional(&mut *tx)
                .await?
                .context("forum topic not found")?;
            let pq = post_sql!(" WHERE p.message_id=$1");
            if let Some(post) = sqlx::query_as::<_, PostRow>(pq)
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await?
            {
                ensure!(
                    post.same_request(channel, topic_id, content, author),
                    "forum post identifier conflict"
                );
                tx.commit().await?;
                return Ok((topic.wire(), post.wire()));
            }
            let time = now_ms();
            sqlx::query("INSERT INTO messages(id,channel_id,sender_id,content,timestamp,reply_to) VALUES($1,$2,$3,$4,$5,NULL)").bind(message_id).bind(channel).bind(&author.user_id).bind(content).bind(time).execute(&mut *tx).await?;
            let query = "UPDATE forum_topics SET reply_count=reply_count+1,updated_at=CASE WHEN updated_at>$1 THEN updated_at ELSE $1 END WHERE channel_id=$2 AND topic_id=$3 RETURNING topic_id,channel_id,title,author_user_id,author_account_id,author_nickname,author_avatar_url,created_at,updated_at,reply_count";
            let topic = sqlx::query_as::<_, TopicRow>(query)
                .bind(time)
                .bind(channel)
                .bind(topic_id)
                .fetch_one(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO forum_posts(message_id,topic_id,post_index,author_account_id,author_nickname,author_avatar_url) VALUES($1,$2,$3,$4,$5,$6)").bind(message_id).bind(topic_id).bind(topic.reply_count).bind(&author.account_id).bind(&author.nickname).bind(&author.avatar_url).execute(&mut *tx).await?;
            let post = sqlx::query_as::<_, PostRow>(pq)
                .bind(message_id)
                .fetch_one(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok((topic.wire(), post.wire()))
        })
    }
}

#[cfg(test)]
mod tests;
