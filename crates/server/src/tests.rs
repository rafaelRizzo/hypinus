use super::*;
use auth::bootstrap_invite;
use protocol::*;
use serde::{Serialize, de::DeserializeOwned};
use tungstenite::client::IntoClientRequest;

fn post<T: DeserializeOwned>(
    url: &str,
    token: &str,
    body: impl Serialize,
) -> std::result::Result<T, u16> {
    let response = ureq::post(url)
        .header("Authorization", format!("Bearer {token}"))
        .send_json(body);
    match response {
        Ok(mut response) => Ok(response.body_mut().read_json().unwrap()),
        Err(ureq::Error::StatusCode(code)) => Err(code),
        Err(error) => panic!("{error}"),
    }
}

fn get<T: DeserializeOwned>(url: &str, token: &str) -> T {
    ureq::get(url)
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap()
}

fn status(url: &str, token: &str) -> u16 {
    match ureq::get(url)
        .header("Authorization", format!("Bearer {token}"))
        .call()
    {
        Ok(_) => 200,
        Err(ureq::Error::StatusCode(code)) => code,
        Err(error) => panic!("{error}"),
    }
}

fn register(api: &str, invite: &str, username: &str) -> std::result::Result<Session, u16> {
    let request = RegisterRequest {
        invite: invite.into(),
        username: username.into(),
        password: "senha-segura".into(),
    };
    post(&format!("{api}/register"), "", request)
}

fn login(api: &str, username: &str, password: &str) -> std::result::Result<Session, u16> {
    let request = LoginRequest {
        username: username.into(),
        password: password.into(),
    };
    post(&format!("{api}/login"), "", request)
}

fn text(body: &str, client_id: &str) -> SendMessage {
    SendMessage {
        body: body.into(),
        topic_id: None,
        reply_to: None,
        attachments: Vec::new(),
        client_id: client_id.into(),
    }
}

fn companies(api: &str, token: &str) -> Vec<Company> {
    get(&format!("{api}/companies"), token)
}

/// A company with its first server and channel.
struct Place {
    company: i64,
    server: i64,
    channel: i64,
}

fn place(api: &str, token: &str, company: i64) -> Place {
    let mine = companies(api, token);
    let server = mine.iter().find(|c| c.id == company).unwrap().servers[0].id;
    let channels: Vec<Channel> = get(&format!("{api}/companies/{company}/channels"), token);
    Place {
        company,
        server,
        channel: channels[0].id,
    }
}

fn invite(api: &str, token: &str, server: i64) -> String {
    let invite: Invite = post(&format!("{api}/servers/{server}/invites"), token, ()).unwrap();
    invite.code
}

fn found_company(api: &str, token: &str, name: &str, join: bool) -> CreatedCompany {
    let new = NewCompany {
        name: name.into(),
        join,
    };
    post(&format!("{api}/companies"), token, new).unwrap()
}

/// Nothing of one company reaches another, not even the instance owner.
fn isolation(api: &str, acme: &Place, ana: &str, bob: &str) -> Session {
    let beta = found_company(api, ana, "Beta", false);
    let carla = register(api, &beta.invite.unwrap(), "carla").unwrap();
    assert!(!carla.member.is_owner);
    let mine = companies(api, &carla.token);
    assert!(mine.len() == 1 && mine[0].name == "Beta" && mine[0].is_admin);
    let beta = place(api, &carla.token, beta.id);
    let messages = format!("{api}/channels/{}/messages", beta.channel);
    let secret: Message = post(&messages, &carla.token, text("segredo da beta", "b1")).unwrap();

    for outsider in [ana, bob] {
        assert!(
            companies(api, outsider)
                .iter()
                .all(|c| c.id != beta.company)
        );
        let company = format!("{api}/companies/{}", beta.company);
        for path in [
            "channels",
            "members",
            "tags",
            "announcements",
            "audit",
            "search?q=segredo",
        ] {
            assert_eq!(
                status(&format!("{company}/{path}"), outsider),
                404,
                "{path}"
            );
        }
        assert_eq!(status(&messages, outsider), 404);
        let members = format!("{api}/servers/{}/members", beta.server);
        assert_eq!(status(&members, outsider), 404);
        let react = React {
            emoji: "👍".into()
        };
        let url = format!("{api}/messages/{}/reactions", secret.id);
        assert_eq!(post::<Message>(&url, outsider, react).err(), Some(404));
        let url = format!("{company}/dms/carla");
        assert_eq!(post::<i64>(&url, outsider, ()).err(), Some(404));
        // Searching their own company finds nothing of the other.
        let url = format!("{api}/companies/{}/search?q=segredo", acme.company);
        assert!(get::<Vec<Message>>(&url, outsider).is_empty());
    }
    // Someone of one company cannot be pulled into a server of another.
    let url = format!("{api}/servers/{}/members/carla", acme.server);
    assert_eq!(post::<()>(&url, ana, ()).err(), Some(404));
    let url = format!("{api}/companies/{}/dms/carla", acme.company);
    assert_eq!(post::<i64>(&url, ana, ()).err(), Some(404));

    let audit: String = get(
        &format!("{api}/companies/{}/audit", beta.company),
        &carla.token,
    );
    assert!(audit.contains("company_created") && !audit.contains("Acme"));
    carla
}

/// A server exists only for who was added to it.
fn servers(api: &str, acme: &Place, ana: &str, bob: &str) {
    let name = Rename {
        name: "Diretoria".into(),
    };
    let url = format!("{api}/companies/{}/servers", acme.company);
    assert_eq!(post::<i64>(&url, bob, &name).err(), Some(403));
    let server: i64 = post(&url, ana, &name).unwrap();
    let channels = format!("{api}/companies/{}/channels", acme.company);
    let all: Vec<Channel> = get(&channels, ana);
    let hidden = all.iter().find(|c| c.server_id == Some(server)).unwrap().id;
    let messages = format!("{api}/channels/{hidden}/messages");

    assert!(
        companies(api, bob)[0]
            .servers
            .iter()
            .all(|s| s.id != server)
    );
    assert_eq!(status(&messages, bob), 404);
    let visible: Vec<Channel> = get(&channels, bob);
    assert!(visible.iter().all(|c| c.id != hidden));

    let member = format!("{api}/servers/{server}/members/bob");
    post::<()>(&member, ana, ()).unwrap();
    assert_eq!(status(&messages, bob), 200);
    ureq::delete(&member)
        .header("Authorization", format!("Bearer {ana}"))
        .call()
        .unwrap();
    assert_eq!(status(&messages, bob), 404);
}

/// Nothing from a private channel or a direct message reaches an outsider.
fn privacy(api: &str, acme: &Place, ana: &str, bob: &str) {
    let secret = NewChannel {
        name: "salarios".into(),
        kind: ChannelKind::Chat,
        private: true,
        user_limit: None,
    };
    let url = format!("{api}/servers/{}/channels", acme.server);
    let secret: Channel = post(&url, ana, secret).unwrap();
    let messages = format!("{api}/channels/{}/messages", secret.id);
    let sent: Message = post(&messages, ana, text("salario confidencial", "p1")).unwrap();

    let channels = format!("{api}/companies/{}/channels", acme.company);
    let visible: Vec<Channel> = get(&channels, bob);
    assert!(visible.iter().all(|c| c.id != secret.id));
    assert_eq!(status(&messages, bob), 404);
    let board = format!("{api}/channels/{}/board", secret.id);
    assert_eq!(status(&board, bob), 404);
    let again = post::<Message>(&messages, bob, text("x", "p2"));
    assert_eq!(again.err(), Some(404));
    let react = React {
        emoji: "👍".into()
    };
    let url = format!("{api}/messages/{}/reactions", sent.id);
    assert_eq!(post::<Message>(&url, bob, react).err(), Some(404));
    let search = format!("{api}/companies/{}/search?q=confidencial", acme.company);
    assert!(get::<Vec<Message>>(&search, bob).is_empty());

    let add = format!("{api}/channels/{}/members/bob", secret.id);
    post::<()>(&add, ana, ()).unwrap();
    assert_eq!(status(&messages, bob), 200);

    // Opening a direct message twice yields the same one.
    let dms = format!("{api}/companies/{}/dms", acme.company);
    let dm: i64 = post(&format!("{dms}/bob"), ana, ()).unwrap();
    let again: i64 = post(&format!("{dms}/ana"), bob, ()).unwrap();
    assert_eq!(dm, again);
    let mine: Vec<Channel> = get(&channels, bob);
    assert!(mine.iter().any(|c| c.id == dm && c.dm && c.name == "ana"));
}

/// Kanban, tags, announcements, webhooks and audit.
fn extras(api: &str, acme: &Place, ana: &str, bob: &str) {
    let url = format!("{api}/servers/{}/channels", acme.server);
    let new = |name: &str, kind| NewChannel {
        name: name.into(),
        kind,
        private: false,
        user_limit: None,
    };
    let denied = post::<Channel>(&url, bob, new("x", ChannelKind::Chat));
    assert_eq!(denied.err(), Some(403));
    let kanban: Channel = post(&url, ana, new("obras", ChannelKind::Kanban)).unwrap();

    let board_url = format!("{api}/channels/{}/board", kanban.id);
    let board: Board = get(&board_url, bob);
    assert_eq!(board.columns.len(), 3);
    let card = NewTopic {
        title: "cartão".into(),
        column_id: Some(board.columns[0].id),
    };
    let topics = format!("{api}/channels/{}/topics", kanban.id);
    let card: i64 = post(&topics, bob, card).unwrap();
    let target = MoveTopic {
        column_id: board.columns[2].id,
    };
    post::<()>(&format!("{api}/topics/{card}/move"), bob, target).unwrap();

    let tag = NewTag {
        name: "urgente".into(),
        color: "red".into(),
    };
    let tags_url = format!("{api}/companies/{}/tags", acme.company);
    post::<()>(&tags_url, ana, tag).unwrap();
    let tags: Vec<Tag> = get(&tags_url, bob);
    let edit = EditTopic {
        title: "cartão".into(),
        description: "detalhe".into(),
        assignee: Some("bob".into()),
        tags: vec![tags[0].id],
    };
    ureq::put(format!("{api}/topics/{card}"))
        .header("Authorization", format!("Bearer {bob}"))
        .send_json(edit)
        .unwrap();
    let board: Board = get(&board_url, bob);
    assert_eq!(board.topics[0].column_id, Some(board.columns[2].id));
    assert_eq!(board.topics[0].assignee.as_deref(), Some("bob"));
    assert_eq!(board.topics[0].tags, [tags[0].id]);

    // Messages inside a card stay out of loose channel history.
    let url = format!("{api}/channels/{}/messages", kanban.id);
    let comment = |topic_id| SendMessage {
        topic_id,
        ..text("no cartão", &format!("k{topic_id:?}"))
    };
    assert_eq!(post::<Message>(&url, bob, comment(None)).err(), Some(404));
    post::<Message>(&url, bob, comment(Some(card))).unwrap();
    let history: History = get(&format!("{url}?topic={card}"), bob);
    assert_eq!(history.messages.len(), 1);

    let announcements = format!("{api}/companies/{}/announcements", acme.company);
    let notice = NewAnnouncement {
        body: "reunião".into(),
    };
    post::<()>(&announcements, ana, notice).unwrap();
    let pending: Vec<Announcement> = get(&announcements, bob);
    assert!(!pending[0].acked && pending[0].acked_by.is_empty());
    let ack = format!("{api}/announcements/{}/ack", pending[0].id);
    post::<()>(&ack, bob, ()).unwrap();
    let seen: Vec<Announcement> = get(&announcements, ana);
    assert_eq!(seen[0].acked_by, ["bob"]);

    let url = format!("{api}/channels/{}/webhook", acme.channel);
    let webhook: Webhook = post(&url, ana, ()).unwrap();
    let host = api.trim_end_matches("/api");
    let hook = format!("{host}{}", webhook.path);
    let build = || WebhookPost {
        text: "build ok".into(),
    };
    post::<()>(&hook, "", build()).unwrap();
    let history: History = get(&format!("{api}/channels/{}/messages", acme.channel), bob);
    assert!(history.messages.last().unwrap().bot);
    let wrong = post::<()>(&format!("{api}/hooks/nada"), "", build());
    assert_eq!(wrong.err(), Some(404));

    let audit: String = get(&format!("{api}/companies/{}/audit", acme.company), ana);
    assert!(audit.contains("announcement_published"));
}

/// Edit, delete, search, password change, deactivation, logout and lockout.
fn account_changes(api: &str, acme: &Place, ana: &str, bob: &str, carla: &str) {
    let messages = format!("{api}/channels/{}/messages", acme.channel);
    let sent: Message = post(&messages, ana, text("100% pronto", "e1")).unwrap();
    let url = format!("{api}/messages/{}", sent.id);
    let bearer = format!("Bearer {ana}");

    // The percent sign is text, not a wildcard.
    let search = format!("{api}/companies/{}/search?q=", acme.company);
    assert_eq!(get::<Vec<Message>>(&format!("{search}0%25"), ana).len(), 1);

    let edit = EditMessage {
        body: "revisado".into(),
    };
    let edited: Message = ureq::put(&url)
        .header("Authorization", &bearer)
        .send_json(edit)
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    assert!(edited.edited && !edited.deleted);

    let removed: Message = ureq::delete(&url)
        .header("Authorization", &bearer)
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    assert!(removed.deleted && removed.body.is_empty());
    // A deleted message disappears, only the audit log keeps its text.
    let history: History = get(&messages, ana);
    assert!(history.messages.iter().all(|m| m.id != sent.id));
    assert!(get::<Vec<Message>>(&format!("{search}revisado"), ana).is_empty());
    let audit: String = get(&format!("{api}/companies/{}/audit", acme.company), ana);
    assert!(audit.contains("100% pronto") && audit.contains("revisado"));

    // An existing account joins a second company with an invite.
    let code = Invite {
        code: invite(api, ana, acme.server),
    };
    let joined: i64 = post(&format!("{api}/join"), carla, code).unwrap();
    assert_eq!(joined, acme.company);
    assert_eq!(companies(api, carla).len(), 2);

    let password = |current: &str| ChangePassword {
        current: current.into(),
        new: "outra-senha-segura".into(),
    };
    let url = format!("{api}/password");
    let wrong = post::<()>(&url, ana, password("senha-errada"));
    assert_eq!(wrong.err(), Some(403));

    // Deactivation takes away one company, not the account.
    let member = format!("{api}/companies/{}/members", acme.company);
    let own = post::<()>(&format!("{member}/ana/disable"), ana, ());
    assert_eq!(own.err(), Some(400));
    post::<()>(&format!("{member}/bob/disable"), ana, ()).unwrap();
    assert!(companies(api, bob).is_empty());
    assert_eq!(status(&messages, bob), 404);
    let back = Invite {
        code: invite(api, ana, acme.server),
    };
    let refused = post::<i64>(&format!("{api}/join"), bob, back);
    assert_eq!(refused.err(), Some(403));
    post::<()>(&format!("{member}/bob/enable"), ana, ()).unwrap();
    assert_eq!(status(&messages, bob), 200);

    post::<()>(&format!("{api}/logout"), bob, ()).unwrap();
    assert_eq!(status(&messages, bob), 401);

    // Five wrong passwords lock the name, and the wrong password change above counts.
    // Last, since the lock also covers password changes.
    for _ in 0..4 {
        assert_eq!(login(api, "ana", "senha-errada").err(), Some(401));
    }
    assert_eq!(login(api, "ana", "senha-errada").err(), Some(429));
}

/// Upload, send, download and orphan cleanup against a real storage.
#[sqlx::test]
#[ignore = "needs PostgreSQL in DATABASE_URL and the S3_* variables"]
async fn attachments_round_trip(db: PgPool) {
    let Some(storage) = files::Storage::from_env().unwrap() else {
        eprintln!("S3_ENDPOINT unset: attachments not tested");
        return;
    };
    let code = bootstrap_invite(&db).await.unwrap().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", listener.local_addr().unwrap());
    let app = router(db.clone(), Some(storage.clone()), None);
    tokio::spawn(async move { axum::serve(listener, app).await });

    let orphan = tokio::task::spawn_blocking(move || {
        let admin = register(&api, &code, "ana").unwrap();
        let company = found_company(&api, &admin.token, "Acme", true).id;
        let acme = place(&api, &admin.token, company);
        let upload = || {
            let new = NewAttachment {
                file_name: "nota.txt".into(),
                mime: "text/plain".into(),
                size: 3,
            };
            let url = format!("{api}/channels/{}/attachments", acme.channel);
            let slot: UploadSlot = post(&url, &admin.token, new).unwrap();
            ureq::put(&slot.url).send("oi!").unwrap();
            slot
        };
        let used = upload();
        let message = SendMessage {
            attachments: vec![used.id],
            ..text("", "a1")
        };
        let url = format!("{api}/channels/{}/messages", acme.channel);
        let sent: Message = post(&url, &admin.token, message).unwrap();
        assert_eq!(sent.attachments.len(), 1);
        // Programs are refused, whatever type the client claims.
        let program = NewAttachment {
            file_name: "jogo.exe".into(),
            mime: "text/plain".into(),
            size: 10,
        };
        let uploads = format!("{api}/channels/{}/attachments", acme.channel);
        assert_eq!(
            post::<UploadSlot>(&uploads, &admin.token, program).err(),
            Some(400)
        );

        let url = format!("{api}/attachments/{}", used.id);
        let download: Download = get(&url, &admin.token);
        let mut file = ureq::get(&download.url).call().unwrap();
        assert_eq!(file.body_mut().read_to_string().unwrap(), "oi!");

        // The picture of a server: only real images, only for who belongs to it.
        let icon = format!("{api}/servers/{}/icon", acme.server);
        let bearer = format!("Bearer {}", admin.token);
        let send = |bytes: &[u8]| {
            ureq::post(&icon)
                .header("Authorization", &bearer)
                .send(bytes)
        };
        assert!(matches!(send(b"<svg/>"), Err(ureq::Error::StatusCode(400))));
        let png = b"\x89PNG\r\n\x1a\nfake";
        send(png).unwrap();
        let server = &companies(&api, &admin.token)[0].servers[0];
        assert!(
            server
                .icon
                .as_ref()
                .is_some_and(|key| key.ends_with(".png"))
        );
        let link: Download = get(&icon, &admin.token);
        let mut file = ureq::get(&link.url).call().unwrap();
        assert_eq!(file.body_mut().read_to_vec().unwrap(), png);
        let other = found_company(&api, &admin.token, "Beta", false);
        let outsider = register(&api, &other.invite.unwrap(), "carla").unwrap();
        assert_eq!(status(&icon, &outsider.token), 404);

        upload()
    })
    .await
    .unwrap();

    // Recent uploads stay, old unused ones go, with their objects.
    assert_eq!(files::purge_orphans(&db, &storage).await.unwrap(), 0);
    sqlx::query("UPDATE attachments SET created_at = now() - INTERVAL '2 days'")
        .execute(&db)
        .await
        .unwrap();
    let key: String = sqlx::query_scalar("SELECT storage_key FROM attachments WHERE id = $1")
        .bind(orphan.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(storage.size_of(&key).await.unwrap(), Some(3));
    assert_eq!(files::purge_orphans(&db, &storage).await.unwrap(), 1);
    assert_eq!(storage.size_of(&key).await.unwrap(), None);
}

/// Only who can see a room gets a token to enter it.
#[sqlx::test]
#[ignore = "needs PostgreSQL in DATABASE_URL"]
async fn rooms_follow_channel_access(db: PgPool) {
    let code = bootstrap_invite(&db).await.unwrap().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", listener.local_addr().unwrap());
    let app = router(db, None, Some(calls::Livekit::fake()));
    tokio::spawn(async move { axum::serve(listener, app).await });

    tokio::task::spawn_blocking(move || {
        let ana = register(&api, &code, "ana").unwrap();
        let company = found_company(&api, &ana.token, "Acme", true).id;
        let acme = place(&api, &ana.token, company);
        let invitation = invite(&api, &ana.token, acme.server);
        let bob = register(&api, &invitation, "bob").unwrap();
        let url = format!("{api}/servers/{}/channels", acme.server);
        let room = |name: &str, private| NewChannel {
            name: name.into(),
            kind: ChannelKind::Voice,
            private,
            user_limit: None,
        };
        let open: Channel = post(&url, &ana.token, room("conversa", false)).unwrap();
        let closed: Channel = post(&url, &ana.token, room("diretoria", true)).unwrap();
        let enter = |channel: i64, token: &str| {
            post::<CallToken>(&format!("{api}/channels/{channel}/call"), token, ())
        };
        let granted = enter(open.id, &bob.token).unwrap();
        assert_eq!(granted.url, "ws://127.0.0.1:9");
        assert_eq!(granted.token.split('.').count(), 3);
        assert_eq!(enter(closed.id, &bob.token).err(), Some(404));
        // A chat channel is not a room.
        assert_eq!(enter(acme.channel, &bob.token).err(), Some(404));
        // Rooms take no messages.
        let messages = format!("{api}/channels/{}/messages", open.id);
        let sent = post::<Message>(&messages, &bob.token, text("oi", "v1"));
        assert_eq!(sent.err(), Some(404));
        let states: Vec<CallState> = get(&format!("{api}/companies/{company}/calls"), &bob.token);
        assert!(states.is_empty());
    })
    .await
    .unwrap();
}

/// The limit of a room is validated, listed and handed to the room server.
#[sqlx::test]
#[ignore = "needs PostgreSQL in DATABASE_URL and a LiveKit in the LIVEKIT_* variables"]
async fn rooms_have_a_limit(db: PgPool) {
    let Some(livekit) = calls::Livekit::from_env().unwrap() else {
        eprintln!("LIVEKIT_API_KEY unset: room limit not tested");
        return;
    };
    let code = bootstrap_invite(&db).await.unwrap().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", listener.local_addr().unwrap());
    let app = router(db, None, Some(livekit.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await });

    let room = tokio::task::spawn_blocking(move || {
        let ana = register(&api, &code, "ana").unwrap();
        let company = found_company(&api, &ana.token, "Acme", true).id;
        let acme = place(&api, &ana.token, company);
        let url = format!("{api}/servers/{}/channels", acme.server);
        let room = |name: &str, kind, user_limit| NewChannel {
            name: name.into(),
            kind,
            private: false,
            user_limit,
        };
        for refused in [
            room("a", ChannelKind::Voice, Some(1)),
            room("b", ChannelKind::Voice, Some(26)),
            room("c", ChannelKind::Chat, Some(5)),
        ] {
            let result = post::<Channel>(&url, &ana.token, refused);
            assert_eq!(result.err(), Some(400));
        }
        let new = room("dupla", ChannelKind::Voice, Some(2));
        let created: Channel = post(&url, &ana.token, new).unwrap();
        let listed: Vec<Channel> = get(&format!("{api}/companies/{company}/channels"), &ana.token);
        let found = listed.iter().find(|c| c.id == created.id).unwrap();
        assert_eq!(found.user_limit, Some(2));
        let call = format!("{api}/channels/{}/call", created.id);
        post::<CallToken>(&call, &ana.token, ()).unwrap();
        created.id
    })
    .await
    .unwrap();
    let limit = livekit.limit_of(room).await.unwrap();
    livekit.delete(room).await.unwrap();
    assert_eq!(limit, Some(2));
}

/// Bootstrap, invites, real-time delivery, then everything else.
#[sqlx::test]
#[ignore = "needs PostgreSQL in DATABASE_URL"]
async fn two_members_chat(db: PgPool) {
    let code = bootstrap_invite(&db).await.unwrap().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move { axum::serve(listener, router(db, None, None)).await });

    tokio::task::spawn_blocking(move || {
        let api = format!("http://{host}/api");
        let admin = register(&api, &code, "ana").unwrap();
        assert!(admin.member.is_owner);
        assert_eq!(register(&api, &code, "eve").err(), Some(403));

        assert!(companies(&api, &admin.token).is_empty());
        let company = found_company(&api, &admin.token, "Acme", true);
        assert!(company.invite.is_none());
        let acme = place(&api, &admin.token, company.id);

        let invitation = invite(&api, &admin.token, acme.server);
        let taken = register(&api, &invitation, "ana");
        assert_eq!(taken.err(), Some(409));
        // The failed attempt above must not have consumed the invite.
        let bob = register(&api, &invitation, "bob").unwrap();
        assert!(!bob.member.is_owner);
        let url = format!("{api}/servers/{}/invites", acme.server);
        assert_eq!(post::<Invite>(&url, &bob.token, ()).err(), Some(403));
        let new = NewCompany {
            name: "Minha".into(),
            join: true,
        };
        let url = format!("{api}/companies");
        let denied = post::<CreatedCompany>(&url, &bob.token, new);
        assert_eq!(denied.err(), Some(403));

        assert!(login(&api, "bob", "senha-segura").is_ok());
        assert_eq!(login(&api, "bob", "senha-errada").err(), Some(401));

        let carla = isolation(&api, &acme, &admin.token, &bob.token);

        let mut request = format!("ws://{host}/api/ws").into_client_request().unwrap();
        let bearer = format!("Bearer {}", bob.token);
        request
            .headers_mut()
            .insert("Authorization", bearer.parse().unwrap());
        let (mut socket, _) = tungstenite::connect(request).unwrap();

        // What happens in another company must not reach bob's socket.
        let beta = companies(&api, &carla.token)[0].id;
        let beta = place(&api, &carla.token, beta);
        let url = format!("{api}/channels/{}/messages", beta.channel);
        post::<Message>(&url, &carla.token, text("só beta", "b2")).unwrap();

        let messages = format!("{api}/channels/{}/messages", acme.channel);
        let denied = post::<Message>(&messages, "x", text("oi", "c1"));
        assert_eq!(denied.err(), Some(401));
        let sent: Message = post(&messages, &admin.token, text("oi", "c1")).unwrap();

        let event = loop {
            if let tungstenite::Message::Text(json) = socket.read().unwrap() {
                match serde_json::from_str::<Event>(&json).unwrap() {
                    Event::Presence(presence) => {
                        assert_eq!(presence.company_id, acme.company);
                        continue;
                    }
                    event => break event,
                }
            }
        };
        let Event::MessageCreated(received) = event else {
            panic!("unexpected event");
        };
        assert_eq!((received.id, received.author.as_str()), (sent.id, "ana"));

        // Resending the same client_id must not duplicate.
        let again: Message = post(&messages, &admin.token, text("oi", "c1")).unwrap();
        assert_eq!(again.id, sent.id);

        let react = format!("{api}/messages/{}/reactions", sent.id);
        let emoji = |emoji: &str| React {
            emoji: emoji.into(),
        };
        let invalid = post::<Message>(&react, &bob.token, emoji("x"));
        assert_eq!(invalid.err(), Some(400));
        let reacted: Message = post(&react, &bob.token, emoji("👍")).unwrap();
        assert_eq!(reacted.reactions[0].members, ["bob"]);
        let replaced: Message = post(&react, &bob.token, emoji("🔥")).unwrap();
        assert_eq!(replaced.reactions.len(), 1);
        let removed: Message = post(&react, &bob.token, emoji("🔥")).unwrap();
        assert!(removed.reactions.is_empty());

        let reply = SendMessage {
            reply_to: Some(sent.id),
            ..text("resposta", "c2")
        };
        let reply: Message = post(&messages, &bob.token, reply).unwrap();
        assert_eq!(reply.reply_to.unwrap().preview, "oi");

        let read = format!("{api}/channels/{}/read", acme.channel);
        let mark = MarkRead {
            message_id: sent.id,
        };
        post::<()>(&read, &bob.token, mark).unwrap();

        let history: History = get(&messages, &bob.token);
        assert_eq!(history.messages.len(), 2);
        assert_eq!(history.reads[0].last_read_id, sent.id);
        assert_eq!(history.member_count, 2);

        servers(&api, &acme, &admin.token, &bob.token);
        privacy(&api, &acme, &admin.token, &bob.token);
        extras(&api, &acme, &admin.token, &bob.token);
        account_changes(&api, &acme, &admin.token, &bob.token, &carla.token);
    })
    .await
    .unwrap();
}
