//! Announcements that ask every member to confirm.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;

use crate::{App, Error, Result, access, audit::audit, auth::Auth, internal};

pub async fn list(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<Json<Vec<Announcement>>> {
    let role = access::company(&app.db, company, member.id).await?;
    let json: String = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(item), '[]')::TEXT FROM (
            SELECT json_build_object(
                'id', a.id, 'author', u.username, 'body', a.body,
                'acked', a.author_id = $1 OR EXISTS (
                    SELECT 1 FROM announcement_acks k WHERE k.announcement_id = a.id AND k.member_id = $1),
                'acked_by', CASE WHEN $2 THEN (
                    SELECT COALESCE(json_agg(m.username ORDER BY m.username), '[]')
                    FROM announcement_acks k JOIN members m ON m.id = k.member_id
                    WHERE k.announcement_id = a.id) ELSE '[]'::json END) AS item
            FROM announcements a JOIN members u ON u.id = a.author_id
            WHERE a.company_id = $3
            ORDER BY a.id DESC LIMIT 20) latest",
    )
    .bind(member.id)
    .bind(role.is_admin)
    .bind(company)
    .fetch_one(&app.db)
    .await?;
    serde_json::from_str(&json).map(Json).map_err(internal)
}

pub async fn publish(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
    Json(req): Json<NewAnnouncement>,
) -> Result<Json<()>> {
    access::company(&app.db, company, member.id)
        .await?
        .require_admin()?;
    if !valid_body(&req.body) {
        return Err(Error(StatusCode::BAD_REQUEST, "comunicado vazio ou longo"));
    }
    sqlx::query("INSERT INTO announcements (company_id, author_id, body) VALUES ($1, $2, $3)")
        .bind(company)
        .bind(member.id)
        .bind(&req.body)
        .execute(&app.db)
        .await?;
    audit(
        &app.db,
        Some(company),
        &member.username,
        "announcement_published",
        &req.body,
    )
    .await?;
    app.publish_company(company, Event::AnnouncementsChanged)
        .await?;
    Ok(Json(()))
}

pub async fn acknowledge(
    State(app): State<App>,
    Auth(member): Auth,
    Path(id): Path<i64>,
) -> Result<Json<()>> {
    let company: i64 = sqlx::query_scalar("SELECT company_id FROM announcements WHERE id = $1")
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or(access::NOT_FOUND)?;
    access::company(&app.db, company, member.id).await?;
    let added = sqlx::query(
        "INSERT INTO announcement_acks (announcement_id, member_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(member.id)
    .execute(&app.db)
    .await?
    .rows_affected();
    if added > 0 {
        audit(
            &app.db,
            Some(company),
            &member.username,
            "announcement_confirmed",
            &id.to_string(),
        )
        .await?;
        app.publish_company(company, Event::AnnouncementsChanged)
            .await?;
    }
    Ok(Json(()))
}
