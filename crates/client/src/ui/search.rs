//! Search results.

use super::{prelude::*, rich::one_line, sidebar::channel_label};

impl Hypinu {
    pub fn results_view(&self, chat: &Chat, results: &[Message], cx: &mut Context<Self>) -> Div {
        let rows: Vec<_> = results
            .iter()
            .map(|message| {
                let (channel, id) = (message.channel_id, message.id);
                let topic = message.topic_id;
                let name = chat
                    .channels
                    .iter()
                    .find(|c| c.id == channel)
                    .map(channel_label)
                    .unwrap_or_default();
                let preview: String = one_line(&message.body).chars().take(100).collect();
                h_flex().child(
                    btn(("result", id as u64))
                        .ghost()
                        .label(format!("{name} · {}: {preview}", message.author))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_at(channel, topic, Some(id), cx)
                        })),
                )
            })
            .collect();
        let current = chat.current;
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(format!("{} resultado(s)", rows.len()))
                    .child(
                        btn("close-search").small().label("Fechar").on_click(
                            cx.listener(move |this, _, _, cx| this.show(current, None, cx)),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .id("results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}
