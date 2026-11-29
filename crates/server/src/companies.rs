//! Companies, their servers and who belongs to each.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use protocol::*;
use sqlx::{PgConnection, PgPool};

use crate::{
    App, Error, Result, access,
    audit::audit,
    auth::{Auth, create_invite, digest},
    internal,
};

fn name(raw: &str) -> Result<&str> {
    let name = raw.trim();
    if valid_text(name, MAX_NAME_CHARS) {
        Ok(name)
    } else {
        Err(Error(StatusCode::BAD_REQUEST, "nome vazio ou longo demais"))
    }
}

/// The member's companies, each with the servers they were added to.
pub async fn list(State(app): State<App>, Auth(member): Auth) -> Result<Json<Vec<Company>>> {
    let json: String = sqlx::query_scalar(
        "SELECT COALESCE(json_agg(json_build_object(
            'id', c.id, 'name', c.name, 'is_admin', cm.is_admin,
            'servers', (SELECT COALESCE(json_agg(json_build_object('id', s.id, 'name', s.name, 'icon', s.icon_key,
                                                 'description', s.description, 'rules', s.rules)
                                                 ORDER BY s.id), '[]')
                        FROM servers s JOIN server_members sm ON sm.server_id = s.id
                        WHERE s.company_id = c.id AND sm.member_id = $1 AND s.archived_at IS NULL))
            ORDER BY c.name), '[]')::TEXT
         FROM companies c JOIN company_members cm ON cm.company_id = c.id
         WHERE cm.member_id = $1 AND cm.disabled_at IS NULL",
    )
    .bind(member.id)
    .fetch_one(&app.db)
    .await?;
    serde_json::from_str(&json).map(Json).map_err(internal)
}

/// A server with its first channel, "geral".
async fn new_server(tx: &mut PgConnection, company: i64, name: &str) -> Result<i64> {
    let server: i64 = sqlx::query_scalar(
        "INSERT INTO servers (company_id, name) VALUES ($1, $2)
         ON CONFLICT (company_id, name) DO NOTHING RETURNING id",
    )
    .bind(company)
    .bind(name)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error(
        StatusCode::CONFLICT,
        "já existe um servidor com esse nome",
    ))?;
    sqlx::query("INSERT INTO channels (company_id, server_id, name) VALUES ($1, $2, 'geral')")
        .bind(company)
        .bind(server)
        .execute(tx)
        .await?;
    Ok(server)
}

async fn join_server(tx: &mut PgConnection, server: i64, member: i64) -> Result<()> {
    sqlx::query(
        "INSERT INTO server_members (server_id, member_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(server)
    .bind(member)
    .execute(tx)
    .await?;
    Ok(())
}

/// Only the instance owner. Either they take part, as admin, or they get an invite
/// for whoever will administer the company, and never see inside it.
pub async fn create(
    State(app): State<App>,
    Auth(member): Auth,
    Json(req): Json<NewCompany>,
) -> Result<Json<CreatedCompany>> {
    if !member.is_owner {
        return Err(Error(StatusCode::FORBIDDEN, "apenas o dono da instalação"));
    }
    let company_name = name(&req.name)?;
    let mut tx = app.db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO companies (name) VALUES ($1) ON CONFLICT (name) DO NOTHING RETURNING id",
    )
    .bind(company_name)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error(
        StatusCode::CONFLICT,
        "já existe uma org com esse nome",
    ))?;
    let server = new_server(&mut tx, id, "Geral").await?;
    let invite = if req.join {
        sqlx::query(
            "INSERT INTO company_members (company_id, member_id, is_admin) VALUES ($1, $2, TRUE)",
        )
        .bind(id)
        .bind(member.id)
        .execute(&mut *tx)
        .await?;
        join_server(&mut tx, server, member.id).await?;
        None
    } else {
        Some(create_invite(&mut tx, Some((id, Some(server))), true).await?)
    };
    tx.commit().await?;
    audit(
        &app.db,
        Some(id),
        &member.username,
        "company_created",
        company_name,
    )
    .await?;
    app.publish_company(id, Event::ChannelsChanged).await?;
    Ok(Json(CreatedCompany { id, invite }))
}

/// Adds the account to the company of a still valid invite.
pub async fn redeem(tx: &mut PgConnection, invite: &str, member: i64) -> Result<Option<i64>> {
    let (company, server, is_admin): (Option<i64>, Option<i64>, bool) = sqlx::query_as(
        "UPDATE invites SET used_at = now()
         WHERE code_hash = $1 AND used_at IS NULL AND expires_at > now()
         RETURNING company_id, server_id, is_admin",
    )
    .bind(digest(invite.trim()))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error(StatusCode::FORBIDDEN, "convite inválido ou expirado"))?;
    let Some(company) = company else {
        return Ok(None);
    };
    // An invite never brings back someone who was deactivated.
    let disabled: Option<bool> = sqlx::query_scalar(
        "INSERT INTO company_members (company_id, member_id, is_admin) VALUES ($1, $2, $3)
         ON CONFLICT (company_id, member_id)
         DO UPDATE SET is_admin = company_members.is_admin OR EXCLUDED.is_admin
         RETURNING disabled_at IS NOT NULL",
    )
    .bind(company)
    .bind(member)
    .bind(is_admin)
    .fetch_optional(&mut *tx)
    .await?;
    if disabled == Some(true) {
        return Err(Error(StatusCode::FORBIDDEN, "acesso desativado nesta org"));
    }
    if let Some(server) = server {
        join_server(tx, server, member).await?;
    }
    Ok(Some(company))
}

/// An existing account joins one more company, or one more server.
pub async fn join(
    State(app): State<App>,
    Auth(member): Auth,
    Json(req): Json<Invite>,
) -> Result<Json<i64>> {
    let mut tx = app.db.begin().await?;
    let company = redeem(&mut tx, &req.code, member.id).await?.ok_or(Error(
        StatusCode::BAD_REQUEST,
        "este convite é para criar a conta do dono",
    ))?;
    tx.commit().await?;
    audit(
        &app.db,
        Some(company),
        &member.username,
        "member_joined",
        "",
    )
    .await?;
    app.publish_company(company, Event::ChannelsChanged).await?;
    Ok(Json(company))
}

/// An invite into one server of the company, by an admin who belongs to it.
pub async fn invite(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
) -> Result<Json<Invite>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let mut tx = app.db.begin().await?;
    let code = create_invite(&mut tx, Some((role.company_id, Some(server))), false).await?;
    tx.commit().await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "invite_created",
        "",
    )
    .await?;
    Ok(Json(Invite { code }))
}

pub async fn create_server(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
    Json(req): Json<Rename>,
) -> Result<Json<i64>> {
    access::company(&app.db, company, member.id)
        .await?
        .require_admin()?;
    let server_name = name(&req.name)?;
    let mut tx = app.db.begin().await?;
    let id = new_server(&mut tx, company, server_name).await?;
    join_server(&mut tx, id, member.id).await?;
    tx.commit().await?;
    audit(
        &app.db,
        Some(company),
        &member.username,
        "server_created",
        server_name,
    )
    .await?;
    app.publish_company(company, Event::ChannelsChanged).await?;
    Ok(Json(id))
}

async fn server_name(db: &PgPool, server: i64) -> Result<String> {
    Ok(sqlx::query_scalar("SELECT name FROM servers WHERE id = $1")
        .bind(server)
        .fetch_one(db)
        .await?)
}

pub async fn rename_server(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
    Json(req): Json<Rename>,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let new = name(&req.name)?;
    let old = server_name(&app.db, server).await?;
    let renamed = sqlx::query(
        "UPDATE servers SET name = $2 WHERE id = $1 AND NOT EXISTS (
             SELECT 1 FROM servers WHERE company_id = $3 AND name = $2 AND id <> $1)",
    )
    .bind(server)
    .bind(new)
    .bind(role.company_id)
    .execute(&app.db)
    .await?
    .rows_affected();
    if renamed == 0 {
        return Err(Error(
            StatusCode::CONFLICT,
            "já existe um servidor com esse nome",
        ));
    }
    let detail = format!("{old} -> {new}");
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "server_renamed",
        &detail,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

pub async fn describe_server(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
    Json(req): Json<ServerAbout>,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let (description, rules) = (req.description.trim(), req.rules.trim());
    if !valid_optional(description, MAX_DESCRIPTION_CHARS)
        || !valid_optional(rules, MAX_MESSAGE_CHARS)
    {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "descrição ou regras longas demais",
        ));
    }
    sqlx::query("UPDATE servers SET description = $2, rules = $3 WHERE id = $1")
        .bind(server)
        .bind(description)
        .bind(rules)
        .execute(&app.db)
        .await?;
    let name = server_name(&app.db, server).await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "server_described",
        &name,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

/// Hides the server and its channels. Messages are kept and the name becomes free.
pub async fn archive_server(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let name = server_name(&app.db, server).await?;
    sqlx::query("UPDATE servers SET archived_at = now(), name = name || ':' || id WHERE id = $1")
        .bind(server)
        .execute(&app.db)
        .await?;
    sqlx::query(
        "DELETE FROM webhooks WHERE channel_id IN (SELECT id FROM channels WHERE server_id = $1)",
    )
    .bind(server)
    .execute(&app.db)
    .await?;
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "server_deleted",
        &name,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

pub async fn server_members(
    State(app): State<App>,
    Auth(member): Auth,
    Path(server): Path<i64>,
) -> Result<Json<Vec<String>>> {
    access::server(&app.db, server, member.id).await?;
    let names = sqlx::query_scalar(
        "SELECT m.username FROM server_members sm
         JOIN members m ON m.id = sm.member_id
         JOIN servers s ON s.id = sm.server_id
         JOIN company_members cm ON cm.company_id = s.company_id AND cm.member_id = m.id
         WHERE sm.server_id = $1 AND cm.disabled_at IS NULL ORDER BY m.username",
    )
    .bind(server)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(names))
}

/// An admin who belongs to the server adds someone of the same company.
pub async fn add_server_member(
    State(app): State<App>,
    Auth(member): Auth,
    Path((server, username)): Path<(i64, String)>,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id)
        .await?
        .require_admin()?;
    let added = sqlx::query(
        "INSERT INTO server_members (server_id, member_id)
         SELECT $1, m.id FROM members m JOIN company_members cm ON cm.member_id = m.id
         WHERE m.username = $2 AND cm.company_id = $3 AND cm.disabled_at IS NULL
         ON CONFLICT DO NOTHING",
    )
    .bind(server)
    .bind(&username)
    .bind(role.company_id)
    .execute(&app.db)
    .await?
    .rows_affected();
    if added == 0 {
        return Err(Error(
            StatusCode::NOT_FOUND,
            "membro não encontrado na org ou já no servidor",
        ));
    }
    let detail = format!("{username} em {}", server_name(&app.db, server).await?);
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "server_member_added",
        &detail,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

/// Anyone leaves. Removing someone else takes an admin who belongs to the server.
pub async fn remove_server_member(
    State(app): State<App>,
    Auth(member): Auth,
    Path((server, username)): Path<(i64, String)>,
) -> Result<Json<()>> {
    let role = access::server(&app.db, server, member.id).await?;
    if username != member.username {
        role.require_admin()?;
    }
    let mut tx = app.db.begin().await?;
    // Private channels of the server are left too: coming back does not restore them.
    sqlx::query(
        "DELETE FROM channel_members
         WHERE member_id = (SELECT id FROM members WHERE username = $2)
           AND channel_id IN (SELECT id FROM channels WHERE server_id = $1)",
    )
    .bind(server)
    .bind(&username)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM server_members
         WHERE server_id = $1 AND member_id = (SELECT id FROM members WHERE username = $2)",
    )
    .bind(server)
    .bind(&username)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let detail = format!("{username} de {}", server_name(&app.db, server).await?);
    audit(
        &app.db,
        Some(role.company_id),
        &member.username,
        "server_member_removed",
        &detail,
    )
    .await?;
    app.publish_company(role.company_id, Event::ChannelsChanged)
        .await?;
    Ok(Json(()))
}

/// Deactivates or reactivates a member in one company. Their messages stay and
/// their other companies are not touched.
async fn set_disabled(
    app: App,
    actor: Member,
    company: i64,
    username: String,
    disabled: bool,
) -> Result<Json<()>> {
    access::company(&app.db, company, actor.id)
        .await?
        .require_admin()?;
    if username == actor.username {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "não é possível desativar a própria conta",
        ));
    }
    let changed = sqlx::query(
        "UPDATE company_members SET disabled_at = CASE WHEN $3 THEN now() END
         WHERE company_id = $1 AND member_id = (SELECT id FROM members WHERE username = $2)
           AND (disabled_at IS NULL) = $3",
    )
    .bind(company)
    .bind(&username)
    .bind(disabled)
    .execute(&app.db)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(Error(StatusCode::NOT_FOUND, "membro não encontrado"));
    }
    let action = if disabled {
        "member_disabled"
    } else {
        "member_enabled"
    };
    audit(&app.db, Some(company), &actor.username, action, &username).await?;
    app.publish_company(company, Event::ChannelsChanged).await?;
    Ok(Json(()))
}

pub async fn disable_member(
    State(app): State<App>,
    Auth(actor): Auth,
    Path((company, username)): Path<(i64, String)>,
) -> Result<Json<()>> {
    set_disabled(app, actor, company, username, true).await
}

pub async fn enable_member(
    State(app): State<App>,
    Auth(actor): Auth,
    Path((company, username)): Path<(i64, String)>,
) -> Result<Json<()>> {
    set_disabled(app, actor, company, username, false).await
}
