use super::{GuildMemberRow, Pool, Result, RoleFullRow};

impl super::super::Storage {
    pub async fn add_guild_member(&self, guild_id: &str, user_id: &str) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "INSERT OR IGNORE INTO guild_members (guild_id,user_id,joined_at) VALUES (?,?,?)",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(super::super::now_ms())
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "INSERT INTO guild_members (guild_id,user_id,joined_at) VALUES ($1,$2,$3) ON CONFLICT (guild_id,user_id) DO NOTHING",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(super::super::now_ms())
                .execute(p)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn remove_guild_member(&self, guild_id: &str, user_id: &str) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query("DELETE FROM guild_members WHERE guild_id=? AND user_id=?")
                    .bind(guild_id)
                    .bind(user_id)
                    .execute(p)
                    .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query("DELETE FROM guild_members WHERE guild_id=$1 AND user_id=$2")
                    .bind(guild_id)
                    .bind(user_id)
                    .execute(p)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn list_guild_members(&self, guild_id: &str) -> Result<Vec<GuildMemberRow>> {
        match &self.pool {
            Pool::Sqlite(p) => Ok(sqlx::query_as::<_, GuildMemberRow>(
                "SELECT gm.user_id, COALESCE(u.nickname, gm.user_id) as nickname, gm.joined_at, \
                 COALESCE((SELECT r.color FROM roles r \
                           JOIN member_roles mr ON r.id=mr.role_id \
                           WHERE mr.guild_id=gm.guild_id AND mr.user_id=gm.user_id \
                           ORDER BY r.position DESC LIMIT 1), '#ffffff') as role_color, \
                 COALESCE((SELECT r.name FROM roles r \
                           JOIN member_roles mr ON r.id=mr.role_id \
                           WHERE mr.guild_id=gm.guild_id AND mr.user_id=gm.user_id \
                           ORDER BY r.position DESC LIMIT 1), 'member') as role_name \
                 FROM guild_members gm LEFT JOIN users u ON gm.user_id=u.pubkey \
                 WHERE gm.guild_id=? ORDER BY gm.joined_at ASC",
            )
            .bind(guild_id)
            .fetch_all(p)
            .await?),
            Pool::Postgres(p) => Ok(sqlx::query_as::<_, GuildMemberRow>(
                "SELECT gm.user_id, COALESCE(u.nickname, gm.user_id) as nickname, gm.joined_at, \
                 COALESCE((SELECT r.color FROM roles r \
                           JOIN member_roles mr ON r.id=mr.role_id \
                           WHERE mr.guild_id=gm.guild_id AND mr.user_id=gm.user_id \
                           ORDER BY r.position DESC LIMIT 1), '#ffffff') as role_color, \
                 COALESCE((SELECT r.name FROM roles r \
                           JOIN member_roles mr ON r.id=mr.role_id \
                           WHERE mr.guild_id=gm.guild_id AND mr.user_id=gm.user_id \
                           ORDER BY r.position DESC LIMIT 1), 'member') as role_name \
                 FROM guild_members gm LEFT JOIN users u ON gm.user_id=u.pubkey \
                 WHERE gm.guild_id=$1 ORDER BY gm.joined_at ASC",
            )
            .bind(guild_id)
            .fetch_all(p)
            .await?),
        }
    }

    pub async fn assign_role(&self, guild_id: &str, user_id: &str, role_id: &str) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "INSERT OR IGNORE INTO member_roles (guild_id,user_id,role_id) VALUES (?,?,?)",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(role_id)
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query("INSERT INTO member_roles (guild_id,user_id,role_id) VALUES ($1,$2,$3) ON CONFLICT (guild_id,user_id,role_id) DO NOTHING")
                    .bind(guild_id)
                    .bind(user_id)
                    .bind(role_id)
                    .execute(p)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn remove_role_from_user(
        &self,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
    ) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "DELETE FROM member_roles WHERE guild_id=? AND user_id=? AND role_id=?",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(role_id)
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "DELETE FROM member_roles WHERE guild_id=$1 AND user_id=$2 AND role_id=$3",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(role_id)
                .execute(p)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn list_guild_roles(&self, guild_id: &str) -> Result<Vec<RoleFullRow>> {
        match &self.pool {
            Pool::Sqlite(p) => Ok(sqlx::query_as::<_, RoleFullRow>(
                "SELECT id, guild_id, name, color, permissions, position, created_at \
                 FROM roles WHERE guild_id=? ORDER BY position DESC",
            )
            .bind(guild_id)
            .fetch_all(p)
            .await?),
            Pool::Postgres(p) => Ok(sqlx::query_as::<_, RoleFullRow>(
                "SELECT id, guild_id, name, color, permissions, position, created_at \
                 FROM roles WHERE guild_id=$1 ORDER BY position DESC",
            )
            .bind(guild_id)
            .fetch_all(p)
            .await?),
        }
    }
}
