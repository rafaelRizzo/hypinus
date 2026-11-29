//! Message text as Markdown. It comes from other people, so it must not reach out
//! by itself: no remote images, and links only open web pages, on a click.

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        text::TextView,
        tooltip::Tooltip,
    },
    *,
};

use super::widgets::{btn, icon};

/// Chat keeps the line breaks that Markdown would join into one paragraph.
fn keep_line_breaks(body: &str) -> String {
    let mut fenced = false;
    let mut lines = body.lines().peekable();
    let mut out = String::with_capacity(body.len() + 16);
    while let Some(line) = lines.next() {
        let fence = line.trim_start().starts_with("```");
        // A fence opened and closed on one line does not start a block.
        if fence && line.matches("```").count() == 1 {
            fenced = !fenced;
        }
        out.push_str(line);
        if let Some(next) = lines.peek() {
            let quoted = |line: &str| line.trim_start().starts_with('>');
            // Markdown would pull the next line into the quote: a blank line ends it.
            if !fenced && quoted(line) && !quoted(next) && !next.trim().is_empty() {
                out.push_str("\n\n");
                continue;
            }
            let paragraph = !fenced && !fence && !line.trim().is_empty() && !next.trim().is_empty();
            if paragraph {
                out.push_str("  ");
            }
            out.push('\n');
        }
    }
    out
}

/// A message as one plain line, for quotes and search results.
pub fn one_line(body: &str) -> String {
    let words = body
        .lines()
        // Fence lines hold only the language of the block.
        .filter(|line| !(line.trim_start().starts_with("```") && line.matches("```").count() == 1))
        .flat_map(str::split_whitespace);
    let line = words.collect::<Vec<_>>().join(" ").replace(['`', '*'], "");
    line.trim().to_string()
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Quotes as a soft block: no bar on the side.
fn quote_style(cx: &App) -> StyleRefinement {
    let mut style = div().px_3().py_1().rounded_md().bg(cx.theme().muted);
    let mut style = std::mem::take(style.style());
    style.border_widths.left = Some(px(0.).into());
    style
}

/// How long the check stays before the button offers to copy again.
const COPIED: Duration = Duration::from_secs(2);

/// Copies a code block, and shows a check to say it did.
fn copy_button(id: SharedString, code: SharedString, window: &mut Window, cx: &mut App) -> Button {
    let copied = window.use_keyed_state(id.clone(), cx, |_, _| false);
    let symbol = if *copied.read(cx) { "check" } else { "copy" };
    btn(id)
        .ghost()
        .xsmall()
        .icon(icon(symbol))
        .tooltip("Copiar código")
        .accessibility_label("Copiar código")
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
            let copied = copied.clone();
            let mark = |value: bool| {
                move |copied: &mut bool, cx: &mut Context<bool>| {
                    *copied = value;
                    cx.notify();
                }
            };
            copied.update(cx, mark(true));
            cx.spawn(async move |cx| {
                cx.background_executor().timer(COPIED).await;
                copied.update(cx, mark(false));
            })
            .detach();
        })
}

pub fn rich_text(id: i64, body: &str, cx: &App) -> TextView {
    TextView::markdown(("body", id as u64), keep_line_breaks(body))
        .selectable(true)
        .blockquote_style(quote_style(cx))
        .code_block_actions(move |block, window, cx| {
            let start = block.span.map_or(0, |span| span.start);
            copy_button(
                SharedString::from(format!("copy-{id}-{start}")),
                block.code(),
                window,
                cx,
            )
        })
        // A remote image would tell its server who read the message, and from where.
        .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
        .on_link_click(|url, _, _, cx| {
            if is_web(url) {
                cx.open_url(url);
            }
        })
        // The real destination, whatever the text of the link says.
        .link_tooltip(|url, window, cx| Tooltip::new(url.clone()).build(window, cx))
}

#[cfg(test)]
mod tests {
    use super::{is_web, keep_line_breaks, one_line};

    #[test]
    fn previews_are_one_plain_line() {
        assert_eq!(one_line("```php\necho(test)\n```"), "echo(test)");
        assert_eq!(one_line("**oi**\n`tudo` bem"), "oi tudo bem");
    }

    #[test]
    fn a_quote_ends_with_its_last_marked_line() {
        assert_eq!(keep_line_breaks("> a\nb"), "> a\n\nb");
        assert_eq!(keep_line_breaks("> a\n> b"), "> a  \n> b");
    }

    #[test]
    fn breaks_lines_outside_code() {
        assert_eq!(keep_line_breaks("a\nb\n\nc"), "a  \nb\n\nc");
        assert_eq!(
            keep_line_breaks("```\nx\ny\n```\nfim"),
            "```\nx\ny\n```\nfim"
        );
        assert_eq!(keep_line_breaks("``` t ```\na\nb"), "``` t ```\na  \nb");
    }

    #[test]
    fn only_web_links_open() {
        assert!(is_web("https://example.com"));
        assert!(!is_web("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_web("javascript:alert(1)"));
    }
}
