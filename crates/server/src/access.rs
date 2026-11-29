//! Who may see and manage what. Every endpoint that touches company data goes
//! through here, and something invisible answers "not found", never "forbidden".

use std::collections::HashSet;

use axum::http::StatusCode;
use sqlx::PgPool;

use crate::{Error, Result};

pub const NOT_FOUND: Error = Error(StatusCode::NOT_FOUND, "item não existe");

/// What the member is to the company that owns the thing they reached.
#[derive(Clone, Copy, sqlx::FromRow)]
pub struct Role {
    pub company_id: i64,
    pub is_admin: bool,
}

impl Role {
    pub fn require_admin(self) -> Result<Self> {
        if self.is_admin {
            Ok(self)
        } else {
            Err(Error(StatusCode::FORBIDDEN, "apenas administradores"))
        }
    }
}

async fn role(db: &PgPool, query: &'static str, id: i64, member: i64) -> Result<Role> {
    sqlx::query_as(query)
        .bind(id)
        .bind(member)
        .fetch_optional(db)
        .await?
        .ok_or(NOT_FOUND)
}

/// An active member of the company.
pub async fn company(db: &PgPool, company: i64, member: i64) -> Result<Role> {
    let query = "SELECT company_id, is_admin FROM company_members
                 WHERE company_id = $1 AND member_id = $2 AND disabled_at IS NULL";
    role(db, query, company, member).await
}

/// Someone added to the server, admin or not.
pub async fn server(db: &PgPool, server: i64, member: i64) -> Result<Role> {
    let query = "SELECT cm.company_id, cm.is_admin FROM servers s
                 JOIN server_members sm ON sm.server_id = s.id AND sm.member_id = $2
                 JOIN company_members cm ON cm.company_id = s.company_id AND cm.member_id = $2
                 WHERE s.id = $1 AND s.archived_at IS NULL AND cm.disabled_at IS NULL";
    role(db, query, server, member).await
}

pub async fn channel(db: &PgPool, channel: i64, member: i64) -> Result<Role> {
    let query = "SELECT cm.company_id, cm.is_admin FROM channels c
                 JOIN company_members cm ON cm.company_id = c.company_id AND cm.member_id = $2
                 WHERE c.id = $1 AND can_see(c.id, $2)";
    role(db, query, channel, member).await
}

/// The channel of a message the member can see, and their role there.
pub async fn message(db: &PgPool, message: i64, member: i64) -> Result<(i64, Role)> {
    let channel_id: i64 = sqlx::query_scalar(
        "SELECT m.channel_id FROM messages m LEFT JOIN topics t ON t.id = m.topic_id
         WHERE m.id = $1 AND t.archived_at IS NULL",
    )
    .bind(message)
    .fetch_optional(db)
    .await?
    .ok_or(NOT_FOUND)?;
    Ok((channel_id, channel(db, channel_id, member).await?))
}

/// The channel of a topic the member can see, and their role there.
pub async fn topic(db: &PgPool, topic: i64, member: i64) -> Result<(i64, Role)> {
    let channel_id: i64 =
        sqlx::query_scalar("SELECT channel_id FROM topics WHERE id = $1 AND archived_at IS NULL")
            .bind(topic)
            .fetch_optional(db)
            .await?
            .ok_or(NOT_FOUND)?;
    Ok((channel_id, channel(db, channel_id, member).await?))
}

/// Who receives the events carrying the content of a channel.
pub async fn channel_audience(db: &PgPool, channel: i64) -> Result<HashSet<i64>> {
    // One round trip: this runs for every message sent.
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT cm.member_id FROM channels c
         JOIN company_members cm ON cm.company_id = c.company_id
         WHERE c.id = $1 AND can_see(c.id, cm.member_id)",
    )
    .bind(channel)
    .fetch_all(db)
    .await?;
    Ok(ids.into_iter().collect())
}

/// Who receives "something changed" signals of a company, without content.
/// Disabled members are included, so that their client notices it lost access.
pub async fn company_audience(db: &PgPool, company: i64) -> Result<HashSet<i64>> {
    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT member_id FROM company_members WHERE company_id = $1")
            .bind(company)
            .fetch_all(db)
            .await?;
    Ok(ids.into_iter().collect())
}
