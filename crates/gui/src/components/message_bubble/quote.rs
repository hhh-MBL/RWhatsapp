//! The quote bar inside a reply.

use gpui::prelude::FluentBuilder as _;
use gpui::{App, Entity, IntoElement, ParentElement, SharedString, Styled, div};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use rwhatsapp_core::{QuotedMessage, plain_message_text};

use crate::app::WhatsAppApp;
use crate::components::parts;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// The message being replied to, drawn inside the replying bubble.
///
/// The bar takes the quoted author's colour — the same hue they carry in the
/// member list and their own bubbles — so who is being answered is legible
/// before the name is read.
pub fn render_quote(
    quoted: &QuotedMessage,
    sender_is_self: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let target = quoted.message_id.clone();
    let is_status = quoted.remote_jid.as_deref() == Some(rwhatsapp_core::STATUS_BROADCAST_JID);
    let hue = if cx.product().palette.is_dark() && sender_is_self {
        gpui::rgb(0x53a6fd).into()
    } else if cx.product().palette.is_dark() && !sender_is_self {
        gpui::rgb(0x53cbb7).into()
    } else {
        cx.product().speaker(&quoted.sender)
    };
    let name: SharedString = crate::i18n::Language::current()
        .quote_author(quoted, sender_is_self)
        .to_owned()
        .into();
    let summary = plain_message_text(crate::i18n::Language::current().quoted_summary(quoted));
    let mut lines = summary
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let first = lines.next().map(SharedString::from);
    let second = lines.next().map(|line| {
        if lines.next().is_some() {
            SharedString::from(format!("{line}…"))
        } else {
            SharedString::from(line)
        }
    });
    let inset_bg = if cx.product().palette.is_dark() {
        gpui::hsla(0.0, 0.0, 0.0, 0.22)
    } else {
        gpui::hsla(0.0, 0.0, 0.0, 0.05)
    };
    Button::new(SharedString::from(format!("quote-{target}")))
        .ghost()
        .w_full()
        .h_auto()
        .relative()
        .flex()
        .items_stretch()
        .pl_0()
        .pr(metrics.space_md())
        .py(metrics.space_sm())
        .rounded(metrics.radius_sm())
        .bg(inset_bg)
        .child(
            parts::detail_stack()
                .relative()
                .pl(metrics.space_lg())
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(metrics.space_xs())
                        .bg(hue)
                        .rounded_full(),
                )
                .gap(metrics.space_xxs())
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(hue)
                        .text_left()
                        .child(crate::emoji::styled(name)),
                )
                .children(first.into_iter().chain(second).map(|line| {
                    parts::one_line()
                        .text_size(metrics.text_secondary())
                        .text_color(cx.theme().muted_foreground)
                        .when(
                            super::super::text_direction::is_rtl(&line),
                            Styled::text_right,
                        )
                        .child(crate::emoji::styled(line))
                })),
        )
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| {
                if is_status {
                    app.open_quoted_status(&target, window, cx);
                } else {
                    app.jump_to_message(&target, cx);
                }
            });
        })
}
