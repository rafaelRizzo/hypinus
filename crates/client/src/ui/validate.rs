//! What the server would refuse, said under the field while it is being typed.

use super::prelude::*;

#[derive(Clone, Copy)]
pub enum Rule {
    /// Company, server or column.
    Name,
    ChannelName,
    Tag,
    Title,
    Description,
    Username,
    Password,
    Announcement,
    /// What a server is for.
    About,
    Rules,
}

impl Rule {
    /// Empty is not a problem to show: the button or the action deals with it.
    pub fn problem(self, text: &str) -> Option<String> {
        // Names are trimmed before they are sent, long texts and passwords are not.
        let text = match self {
            Rule::Description | Rule::Password | Rule::Announcement | Rule::Rules => text,
            _ => text.trim(),
        };
        if text.is_empty() {
            return None;
        }
        let longer = |max: usize| {
            let count = text.chars().count();
            (count > max).then(|| format!("Máximo de {max} caracteres ({count})"))
        };
        match self {
            Rule::Name => longer(MAX_NAME_CHARS),
            Rule::ChannelName => longer(MAX_NAME_CHARS)
                .or_else(|| (!valid_channel_name(text)).then(|| "O nome não pode ter ':'".into())),
            Rule::Tag => longer(MAX_TAG_CHARS),
            Rule::Title => longer(MAX_TITLE_CHARS),
            Rule::Description | Rule::Announcement | Rule::Rules => longer(MAX_MESSAGE_CHARS),
            Rule::About => longer(MAX_DESCRIPTION_CHARS),
            Rule::Username => (!valid_username(&text.to_lowercase()))
                .then(|| "3 a 32 caracteres: a-z, 0-9, _ . -".into()),
            Rule::Password => (!valid_password(text)).then(|| "8 a 128 caracteres".into()),
        }
    }
}

impl Hypinu {
    pub fn problem(&self, rule: Rule, state: &Entity<InputState>, cx: &App) -> Option<String> {
        rule.problem(&state.read(cx).value())
    }

    /// A field with its problem, if any, right below.
    pub fn checked(
        &self,
        rule: Rule,
        field: impl IntoElement,
        state: &Entity<InputState>,
        cx: &App,
    ) -> Div {
        self.under(rule, field, &state.read(cx).value(), cx)
    }

    /// Same as `checked`, for what is not a one line field.
    pub fn under(&self, rule: Rule, field: impl IntoElement, text: &str, cx: &App) -> Div {
        let hint = rule
            .problem(text)
            .map(|problem| div().text_xs().text_color(cx.theme().danger).child(problem));
        v_flex().gap_1().child(field).children(hint)
    }
}

#[cfg(test)]
mod tests {
    use super::Rule;

    #[test]
    fn matches_the_server() {
        assert!(Rule::ChannelName.problem("").is_none());
        assert!(Rule::ChannelName.problem(&"é".repeat(40)).is_none());
        assert!(Rule::ChannelName.problem(&"é".repeat(41)).is_some());
        assert!(Rule::ChannelName.problem("a:b").is_some());
        assert!(Rule::Username.problem("Ana").is_none());
        assert!(Rule::Password.problem("1234567").is_some());
    }
}
