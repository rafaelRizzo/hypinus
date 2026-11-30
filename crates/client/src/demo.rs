//! Sample data to look at the screens without a server (debug builds only):
//! set `HYPINU_DEMO` to `chat`, `forum`, `kanban`, `topic`, `admin`, `account`, `saved`, `confirm`, `window` or `update`.
//! Actions will fail.

use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use protocol::*;

use crate::{Chat, Hypinu, net::Api};

fn channel(id: i64, name: &str, kind: ChannelKind, private: bool, unread: u32) -> Channel {
    Channel {
        id,
        server_id: Some(1),
        name: name.into(),
        kind,
        private,
        dm: false,
        unread,
        user_limit: (kind == ChannelKind::Voice).then_some(5),
        slow_seconds: 0,
    }
}

fn message(id: i64, author: &str, body: &str, minutes_ago: i64) -> Message {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    Message {
        id,
        channel_id: 1,
        topic_id: None,
        author: author.into(),
        edited: false,
        pinned: false,
        deleted: false,
        bot: false,
        body: body.into(),
        created_at: now - minutes_ago * 60_000,
        reply_to: None,
        reactions: Vec::new(),
        attachments: Vec::new(),
    }
}

fn board() -> Board {
    let topic = |id, title: &str, column, assignee: Option<&str>, tags: &[i64]| Topic {
        id,
        channel_id: 3,
        title: title.into(),
        description: String::new(),
        column_id: column,
        assignee: assignee.map(Into::into),
        tags: tags.to_vec(),
        author: "ana".into(),
    };
    let column = |id, name: &str| Column {
        id,
        name: name.into(),
    };
    let tag = |id, name: &str, color: &str| Tag {
        id,
        name: name.into(),
        color: color.into(),
    };
    Board {
        columns: vec![
            column(1, "A fazer"),
            column(2, "Fazendo"),
            column(3, "Feito"),
        ],
        topics: vec![
            topic(
                1,
                "Trocar o certificado do proxy",
                Some(1),
                Some("bruno"),
                &[1],
            ),
            topic(2, "Revisar texto do contrato", Some(1), None, &[2]),
            topic(
                3,
                "Migrar o servidor de arquivos",
                Some(2),
                Some("ana"),
                &[1, 2],
            ),
            topic(4, "Comprar headsets", Some(3), Some("carla"), &[]),
        ],
        tags: vec![tag(1, "urgente", "red"), tag(2, "infra", "blue")],
        members: vec!["ana".into(), "bruno".into(), "carla".into()],
    }
}

impl Hypinu {
    /// Returns whether demo mode took over.
    pub fn start_demo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if std::env::var("HYPINU_DEMO").as_deref() == Ok("splash") {
            self.restoring = true;
            return true;
        }
        let Ok(screen) = std::env::var("HYPINU_DEMO") else {
            return false;
        };
        // The sign in screen with a newer release published.
        if screen == "update" {
            self.update = Some("v0.1.9".into());
            return true;
        }
        // The first screen, with servers already signed in to.
        if screen == "servers" {
            self.saved_servers = vec![
                "https://chat.suaempresa.com.br".into(),
                "https://chat.acme.com".into(),
            ];
            return true;
        }
        // Dialogs need the window root, which only exists after this returns.
        if screen == "admin" {
            cx.defer_in(window, |this, window, cx| {
                this.open_server_settings(window, cx)
            });
        } else if screen == "channel" {
            cx.defer_in(window, |this, window, cx| {
                this.open_channel_settings(window, cx)
            });
        } else if screen == "new-channel" {
            cx.defer_in(window, |this, window, cx| {
                this.update_chat(cx, |chat| chat.new_kind = ChannelKind::Forum);
                this.open_new_channel(window, cx)
            });
        } else if screen == "new-room" {
            cx.defer_in(window, |this, window, cx| {
                this.open_new_channel(window, cx);
                this.update_chat(cx, |chat| {
                    chat.new_kind = ChannelKind::Voice;
                    chat.new_limit = Some(5);
                });
            });
        } else if screen == "new-company" {
            cx.defer_in(window, |this, window, cx| this.open_new_company(window, cx));
        } else if screen == "new-server" {
            cx.defer_in(window, |this, window, cx| this.open_new_server(window, cx));
        } else if screen == "share" {
            cx.defer_in(window, |this, window, cx| this.open_share(window, cx));
        } else if screen == "confirm" {
            cx.defer_in(window, |this, window, cx| {
                let warning = crate::ui::Warning {
                    title: "Apagar a mensagem de bruno?".into(),
                    detail: "Ela some para todos. O texto original fica no log de auditoria.",
                    verb: "Apagar",
                };
                this.confirm(warning, window, cx, |_, _, _| {});
            });
        } else if screen == "account" {
            cx.defer_in(window, |this, window, cx| this.open_account(window, cx));
        } else if screen == "window" {
            cx.defer_in(window, |this, window, cx| {
                this.open_account(window, cx);
                // The "Janela" section.
                this.account_tab = 5;
            });
        } else if screen == "about" {
            cx.defer_in(window, |this, window, cx| {
                this.open_panel("Sobre o servidor", Hypinu::about_body, window, cx)
            });
        }
        let channels = vec![
            channel(1, "geral", ChannelKind::Chat, false, 0),
            channel(2, "diretoria", ChannelKind::Chat, true, 3),
            channel(3, "obras", ChannelKind::Kanban, false, 0),
            channel(4, "ideias", ChannelKind::Forum, false, 0),
            channel(7, "Conversa", ChannelKind::Voice, false, 0),
            Channel {
                server_id: None,
                dm: true,
                ..channel(5, "bruno", ChannelKind::Chat, true, 12)
            },
        ];
        let member = Member {
            id: 1,
            username: "ana".into(),
            is_owner: true,
        };
        let api = Api::new("http://127.0.0.1:9".into());
        let mut chat = Chat::new(api, member, Task::ready(()));
        let server = |id, name: &str| Server {
            id,
            name: name.into(),
            icon: None,
            description: if id == 1 {
                "Assuntos de todo mundo".into()
            } else {
                String::new()
            },
            rules: if id == 1 {
                "- Seja gentil\n- **Sem** spam".into()
            } else {
                String::new()
            },
        };
        let company = |id, name: &str, servers| Company {
            id,
            name: name.into(),
            is_admin: true,
            servers,
        };
        chat.companies = vec![
            company(1, "Acme", vec![server(1, "Geral"), server(2, "Financeiro")]),
            company(2, "Beta", Vec::new()),
        ];
        (chat.company, chat.server) = (1, Some(1));
        chat.channels = channels;
        chat.loading.workspace = false;
        chat.admin_open = screen == "admin";
        if screen == "typing" {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            chat.typing.insert((1, None, "bruno".into()), until);
        }
        chat.direct = screen.starts_with("dm");
        chat.current = match screen.as_str() {
            "dm" | "dmcall" => 5,
            "kanban" | "topic" => 3,
            "forum" => 4,
            _ => 1,
        };
        chat.topic = (screen == "topic").then_some(3);
        chat.online = true;
        chat.presence.insert(1, vec!["ana".into(), "bruno".into()]);
        chat.statuses
            .insert(1, [("bruno".to_string(), Status::Dnd)].into());
        chat.people = vec!["ana".into(), "bruno".into(), "carla".into()];
        chat.server_people = vec!["ana".into(), "bruno".into()];
        chat.members = chat.people.clone();
        chat.roles.owners = vec!["ana".into()];
        chat.roles.admins = vec!["bruno".into()];
        // Nothing to report to a server that is not there.
        chat.read_sent = i64::MAX;
        chat.has_older = Some(false);
        chat.board = board();

        let mut first = message(
            1,
            "bruno",
            "Bom dia! O servidor novo chegou, instalo hoje à tarde.",
            95,
        );
        first.reactions = vec![Reaction {
            emoji: "👍".into(),
            members: vec!["ana".into(), "carla".into()],
        }];
        let mut reply = message(
            2,
            "ana",
            "Perfeito. Rode **antes** de migrar:\n```\ndocker compose exec db pg_dump hypinu\n```\n- avise o *financeiro*\n- veja https://exemplo.com",
            90,
        );
        reply.reply_to = Some(Quote {
            id: 1,
            author: "bruno".into(),
            preview: first.body.clone(),
        });
        let mut file = message(3, "carla", "Segue o orçamento atualizado.", 40);
        file.attachments = vec![Attachment {
            id: 1,
            file_name: "orcamento-2026.pdf".into(),
            mime: "application/pdf".into(),
            size: 184_320,
        }];
        let mut bot = message(4, "webhook", "Build #214 concluído com sucesso.", 12);
        bot.bot = true;
        let last = message(5, "ana", "> prazo é sexta\nObrigada, vou revisar.", 5);
        for mut item in [first, reply, file, bot, last] {
            // The sample conversation lives wherever the screen is looking.
            (item.channel_id, item.topic_id) = (chat.current, chat.topic);
            chat.insert(item);
        }
        chat.rooms.insert(7, vec!["bruno".into(), "carla".into()]);
        // The direct message with a call: waiting to be answered, or answered.
        if screen == "dm" {
            chat.rooms.insert(5, vec!["bruno".into()]);
        }
        if screen == "dmcall" {
            chat.rooms.insert(5, vec!["ana".into(), "bruno".into()]);
            let peer = |name: &str, me| crate::call::Peer {
                name: name.into(),
                person: name.into(),
                me,
                muted: false,
                speaking: !me,
                sharing: false,
                sound: false,
            };
            let peers = vec![peer("ana", true), peer("bruno", false)];
            chat.call = Some(crate::actions::calls::InCall::demo(5, 1, "bruno", peers));
        }
        if screen == "room" || screen == "incall" {
            chat.current = 7;
        }
        if screen == "incall" {
            let peer = |name: &str, me, muted, speaking, sharing| crate::call::Peer {
                name: name.into(),
                person: name.into(),
                me,
                muted,
                speaking,
                sharing,
                sound: sharing,
            };
            let peers = vec![
                peer("ana", true, false, false, false),
                peer("bruno", false, false, true, true),
                peer("carla", false, true, false, false),
            ];
            let mut call = crate::actions::calls::InCall::demo(7, 1, "Conversa", peers);
            call.watching = std::env::var_os("HYPINU_DEMO_OFFER")
                .is_none()
                .then(|| "bruno".into());
            // Point HYPINU_DEMO_FILE to a picture to stand for the shared screen.
            if let Some(picture) = std::env::var("HYPINU_DEMO_FILE")
                .ok()
                .and_then(|path| image::open(path).ok())
            {
                let mut bgra = picture.to_rgba8();
                bgra.pixels_mut().for_each(|p| p.0.swap(0, 2));
                let frames = vec![image::Frame::new(bgra)];
                let image = std::sync::Arc::new(RenderImage::new(frames));
                call.picture = Some(("bruno".into(), 1, image));
            }
            chat.call = Some(call);
        }
        if screen == "announcement" {
            let notice = |id, body: &str, acked, acked_by: &[&str]| Announcement {
                id,
                author: "ana".into(),
                body: body.into(),
                acked,
                acked_by: acked_by.iter().map(ToString::to_string).collect(),
            };
            chat.announcements = vec![
                notice(
                    2,
                    "Nova política de senhas a partir de segunda.",
                    false,
                    &[],
                ),
                notice(1, "Escritório fechado na sexta.", true, &["bruno", "carla"]),
            ];
            chat.announcements_open = true;
        }
        if screen == "saved" {
            chat.saved.insert(1, "orcamento-2026.pdf".into());
        }
        if screen == "sending" {
            // Point HYPINU_DEMO_FILE to a picture to see it on its way.
            let files = std::env::var("HYPINU_DEMO_FILE")
                .into_iter()
                .chain(["Cargo.toml".into()])
                .map(Into::into)
                .collect();
            chat.queue("Segue a foto e o arquivo.".into(), None, files);
        }
        if screen == "picture" || screen == "viewer" {
            let mut shared = message(6, "bruno", "olha a tela", 2);
            shared.attachments = vec![Attachment {
                id: 3,
                file_name: "{636F6B20-2C0F}.png".into(),
                mime: "image/png".into(),
                size: 2_000,
            }];
            (shared.channel_id, shared.topic_id) = (chat.current, chat.topic);
            if let Ok(path) = std::env::var("HYPINU_DEMO_FILE") {
                if let Ok(size) = image::image_dimensions(&path) {
                    chat.dimensions.insert(3, size);
                }
                chat.images.insert(3, path.into());
            }
            let attachment = shared.attachments[0].clone();
            chat.insert(shared);
            if screen == "viewer" {
                cx.defer_in(window, |this, _, cx| this.open_viewer(attachment, cx));
            }
        }
        if screen == "recorded" {
            let peaks = (0..48)
                .map(|i| (i as f32 * 0.4).sin().abs() * 0.7 + 0.2)
                .collect();
            let path = std::path::PathBuf::from("mensagem-de-voz.wav");
            chat.draft_waves
                .insert(path.clone(), crate::media::Waveform { peaks, seconds: 5. });
            chat.pending = vec![path];
        }
        if screen == "draft" {
            chat.pending = std::env::var("HYPINU_DEMO_FILE")
                .into_iter()
                .chain(["Cargo.toml".into()])
                .map(Into::into)
                .collect();
        }
        if screen == "failed" {
            chat.queue("Segue o relatório do mês.".into(), None, Vec::new());
            let id = chat.outbox[0].id;
            chat.outbox[0].error = Some("sem conexão com o servidor".into());
            chat.touch(id);
        }
        if screen == "voice" {
            let mut voice = message(6, "bruno", "", 3);
            voice.attachments = vec![Attachment {
                id: 2,
                file_name: "mensagem-de-voz.wav".into(),
                mime: "audio/wav".into(),
                size: 96_000,
            }];
            (voice.channel_id, voice.topic_id) = (chat.current, chat.topic);
            let peaks = (0..48)
                .map(|i| (i as f32 * 0.55).sin().abs() * 0.8 + 0.1)
                .collect();
            chat.waveforms
                .insert(2, crate::media::Waveform { peaks, seconds: 7. });
            chat.insert(voice);
        }
        if screen == "code" {
            let mut code = message(6, "ana", "```php\necho(test)\n```", 4);
            (code.channel_id, code.topic_id) = (chat.current, chat.topic);
            chat.insert(code);
            // Keeps the actions of that row on screen.
            chat.picking = Some(6);
        }

        self.chat = Some(chat);
        self.add_volumes(cx);
        cx.notify();
        true
    }
}
