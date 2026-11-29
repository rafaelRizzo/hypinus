//! Topics, cards, columns and tags.

use gpui_kit::*;
use protocol::*;

use crate::{Hypinu, ui::Rule};

impl Hypinu {
    /// Loads the title and description of a topic into the edit fields.
    pub fn edit_fields(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        let Some(topic) = chat.board.topics.iter().find(|t| t.id == id) else {
            return;
        };
        let (title, description) = (topic.title.clone(), topic.description.clone());
        chat.loaded_topic = Some(id);
        self.edit_title
            .update(cx, |field, cx| field.set_value(title, window, cx));
        self.edit_description
            .update(cx, |field, cx| field.set_value(description, window, cx));
        cx.notify();
    }

    pub fn open_topic(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let channel = chat.current;
        self.show(channel, Some(id), cx);
    }

    pub fn create_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.item_title.read(cx).value().trim().to_string();
        let Some(chat) = &self.chat else { return };
        if title.is_empty() || Rule::Title.problem(&title).is_some() || self.busy {
            return;
        }
        let (api, channel) = (chat.api.clone(), chat.current);
        // New cards start in the first column.
        let column_id = chat.board.columns.first().map(|c| c.id);
        let topic = NewTopic { title, column_id };
        let work = move || api.post::<i64>(&format!("channels/{channel}/topics"), topic);
        self.request(window, cx, work, |this, _, window, cx| {
            this.item_title
                .update(cx, |field, cx| field.set_value("", window, cx));
            this.load_board(cx);
        });
    }

    /// Saves the title and description being edited and goes back to reading.
    pub fn save_topic_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let Some(id) = chat.loaded_topic.filter(|id| chat.topic == Some(*id)) else {
            return;
        };
        let Some(topic) = chat.board.topics.iter().find(|t| t.id == id) else {
            return;
        };
        let edit = EditTopic {
            title: self.edit_title.read(cx).value().trim().to_string(),
            description: self.edit_description.read(cx).value().to_string(),
            assignee: topic.assignee.clone(),
            tags: topic.tags.clone(),
        };
        if Rule::Title.problem(&edit.title).is_some()
            || Rule::Description.problem(&edit.description).is_some()
        {
            return;
        }
        let api = chat.api.clone();
        let work = move || api.put::<()>(&format!("topics/{id}"), edit);
        // What was typed stays on screen until the server accepts it.
        self.request(window, cx, work, |this, (), _, cx| {
            if let Some(chat) = &mut this.chat {
                chat.loaded_topic = None;
            }
            this.load_board(cx);
        });
    }

    /// Sends a board change and reloads. Others are told by the server.
    pub fn change_board(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(crate::net::Api) -> Result<(), String> + Send + 'static,
    ) {
        self.background(cx, work, |this, (), cx| this.load_board(cx));
    }

    pub fn save_topic(&mut self, id: i64, edit: EditTopic, cx: &mut Context<Self>) {
        self.change_board(cx, move |api| api.put(&format!("topics/{id}"), edit));
    }

    pub fn move_card(&mut self, id: i64, column_id: i64, cx: &mut Context<Self>) {
        self.change_board(cx, move |api| {
            api.post(&format!("topics/{id}/move"), MoveTopic { column_id })
        });
    }

    pub fn label(&mut self, rule: Rule, cx: &mut Context<Self>) -> Option<String> {
        let name = self.label_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.fail("digite o nome no campo de coluna ou tag", cx);
            return None;
        }
        if let Some(problem) = rule.problem(&name) {
            self.fail(problem, cx);
            return None;
        }
        Some(name)
    }
}
impl Hypinu {
    pub fn delete_topic(&mut self, topic: i64, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let channel = chat.current;
        self.background(
            cx,
            move |api| api.post::<()>(&format!("topics/{topic}/archive"), ()),
            move |this, (), cx| this.show(channel, None, cx),
        );
    }

    /// Renames a tag to what is typed in the column and tag field.
    pub fn rename_tag(&mut self, tag: i64, cx: &mut Context<Self>) {
        let name = self.label_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return self.fail("digite o novo nome no campo de tag", cx);
        }
        if let Some(problem) = Rule::Tag.problem(&name) {
            return self.fail(problem, cx);
        }
        self.change(cx, move |api| {
            api.put(&format!("tags/{tag}"), Rename { name })
        });
    }

    pub fn delete_tag(&mut self, tag: i64, cx: &mut Context<Self>) {
        self.change(cx, move |api| api.delete(&format!("tags/{tag}")));
    }
}
