//! The audit log: what happened, exportable by admins.

use axum::{
    Json,
    extract::{Path, State},
    http::header,
    response::IntoResponse,
};
use sqlx::{PgPool, Row};

use crate::{App, Result, access, auth::Auth};

/// `company` is `None` for what concerns only an account.
pub async fn audit(
    db: &PgPool,
    company: Option<i64>,
    actor: &str,
    action: &str,
    detail: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO audit_log (company_id, actor, action, detail) VALUES ($1, $2, $3, $4)",
    )
    .bind(company)
    .bind(actor)
    .bind(action)
    .bind(detail)
    .execute(db)
    .await?;
    Ok(())
}

/// Quotes a CSV field and defuses spreadsheet formulas.
fn csv_field(value: &str) -> String {
    let formula = value.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let prefix = if formula { "'" } else { "" };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

/// The log of one company. Account events (login, password) belong to the instance
/// and are not exported: a login may serve several companies.
// shortcut: exports the whole log at once, add a date range when it grows large.
pub async fn export(
    State(app): State<App>,
    Auth(member): Auth,
    Path(company): Path<i64>,
) -> Result<impl IntoResponse> {
    access::company(&app.db, company, member.id)
        .await?
        .require_admin()?;
    audit(
        &app.db,
        Some(company),
        &member.username,
        "audit_exported",
        "",
    )
    .await?;
    let rows = sqlx::query(
        "SELECT to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                actor, action, detail FROM audit_log WHERE company_id = $1 ORDER BY id",
    )
    .bind(company)
    .fetch_all(&app.db)
    .await?;
    let mut csv = String::from("data,autor,acao,detalhe\r\n");
    for row in rows {
        let fields = ["at", "actor", "action", "detail"].map(|name| csv_field(row.get(name)));
        csv.push_str(&fields.join(","));
        csv.push_str("\r\n");
    }
    // Sent as JSON like every other answer: the client writes the file.
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(csv)))
}

#[cfg(test)]
mod tests {
    use super::csv_field;

    #[test]
    fn csv_is_quoted_and_formulas_defused() {
        assert_eq!(csv_field("a \"b\", c"), "\"a \"\"b\"\", c\"");
        assert_eq!(csv_field("=1+1"), "\"'=1+1\"");
        assert_eq!(csv_field("@cmd"), "\"'@cmd\"");
    }
}
