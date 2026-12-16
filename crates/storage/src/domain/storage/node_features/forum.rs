use super::{
    Context, ForumAuthor, ForumPost, ForumTopic, Pool, PostRow, Result, Storage, TopicRow, ensure,
    now_ms, validate_post,
};

impl Storage {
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
        author: &ForumAuthor,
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
        author: &ForumAuthor,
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
