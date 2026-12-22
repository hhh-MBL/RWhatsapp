//! Business choices with reviewed replies and web links.
use crate::components::rich_text_selection::{MessageSelection, MessageTextSegment};
use crate::components::{BubbleText, render_message_segment};
use crate::theme::ActiveProductTheme as _;
use crate::theme::Metrics;
use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use rwhatsapp_core::BusinessContent;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct BusinessText {
    header: BubbleText,
    footer: BubbleText,
    header_key: MessageSelection,
    footer_key: MessageSelection,
    header_id: SharedString,
    footer_id: SharedString,
    button_ids: Arc<[SharedString]>,
}
impl BusinessText {
    pub(crate) fn new(id: &str, content: &BusinessContent) -> Self {
        Self {
            header: BubbleText::of(&content.header),
            footer: BubbleText::of(&content.footer),
            header_key: MessageSelection {
                message_id: Arc::from(id),
                segment: MessageTextSegment::Header,
            },
            footer_key: MessageSelection {
                message_id: Arc::from(id),
                segment: MessageTextSegment::Footer,
            },
            header_id: format!("business-header-{id}").into(),
            footer_id: format!("business-footer-{id}").into(),
            button_ids: content
                .buttons
                .iter()
                .enumerate()
                .map(|(ix, _)| format!("business-button-{id}-{ix}").into())
                .collect(),
        }
    }
    pub(crate) fn link_targets(&self) -> impl Iterator<Item = &SharedString> {
        self.header
            .link_targets()
            .iter()
            .chain(self.footer.link_targets().iter())
    }
}

pub(super) fn render_header(
    parsed: Option<&BusinessText>,
    order: u64,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let id = parsed
        .map(|p| p.header_id.clone())
        .unwrap_or_else(|| "business-header-unavailable".into());
    let selector = id.clone();
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .min_w_0()
        .text_size(metrics.text_body())
        .text_color(cx.theme().foreground)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .when_some(parsed, |el, parsed| {
            el.when(!parsed.header.is_empty(), |el| {
                el.child(render_message_segment(
                    &parsed.header,
                    parsed.header_key.clone(),
                    order.saturating_mul(3),
                    cx,
                ))
            })
        })
}

pub(super) fn render_footer(
    content: &BusinessContent,
    parsed: Option<&BusinessText>,
    order: u64,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let id = parsed
        .map(|p| p.footer_id.clone())
        .unwrap_or_else(|| "business-footer-unavailable".into());
    let selector = id.clone();
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .flex()
        .flex_col()
        .min_w_0()
        .gap(metrics.space_xs())
        .text_size(metrics.text_small())
        .text_color(cx.theme().muted_foreground)
        .when_some(parsed, |el, parsed| {
            el.when(!parsed.footer.is_empty(), |el| {
                el.child(render_message_segment(
                    &parsed.footer,
                    parsed.footer_key.clone(),
                    order.saturating_mul(3).saturating_add(2),
                    cx,
                ))
            })
        })
        .children(content.notice.clone())
}

pub(super) fn render_choices(
    entity: gpui::Entity<crate::app::WhatsAppApp>,
    jid: SharedString,
    message_id: String,
    content: &BusinessContent,
    parsed: Option<&BusinessText>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.product();
    let surface = theme.hsla(theme.palette.message_received);
    let hover_bg = if theme.palette.is_dark() {
        gpui::Hsla::from(gpui::rgb(0x2f3333))
    } else {
        gpui::Hsla::from(gpui::rgb(0xe8edeb))
    };
    let active_bg = if theme.palette.is_dark() {
        gpui::Hsla::from(gpui::rgb(0x3a3f3f))
    } else {
        gpui::Hsla::from(gpui::rgb(0xdbe3e0))
    };
    let ink = cx.theme().primary;
    let pair = content.buttons.len() == 2
        && content
            .buttons
            .iter()
            .all(|b| b.label.chars().count() <= 12);
    div()
        .w_full()
        .flex()
        .when(!pair, |el| el.flex_col())
        .gap(metrics.space_xxs())
        .pt(metrics.space_xxs())
        .children(content.buttons.iter().enumerate().map(|(ix, button)| {
            let id = parsed
                .and_then(|p| p.button_ids.get(ix))
                .cloned()
                .unwrap_or_else(|| format!("business-choice-{ix}").into());
            let selector = id.clone();
            let url = button.web_url();
            let reply = button.action == rwhatsapp_core::BusinessAction::Reply;
            let (entity, jid, message_id, label) = (
                entity.clone(),
                jid.clone(),
                message_id.clone(),
                button.label.clone(),
            );
            Button::new(id)
                .debug_selector(move || selector.to_string())
                .min_w_0()
                .when(!pair, |el| el.w_full())
                .when(pair, |el| el.flex_1())
                .h(metrics.filter_chip_height() + metrics.space_xxs())
                .rounded(metrics.radius_sm())
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(surface)
                        .foreground(ink)
                        .hover(hover_bg)
                        .active(active_bg),
                )
                .bg(surface)
                .hover(move |s| s.bg(hover_bg))
                .disabled(!reply && url.is_none())
                .tooltip(if reply {
                    "Review text reply".to_owned()
                } else if let Some(target) = &url {
                    target.clone()
                } else {
                    button.action.unavailable_reason().to_owned()
                })
                .on_click(move |_, w, cx| {
                    if let Some(target) = &url {
                        cx.open_url(target);
                    } else if reply {
                        entity.update(cx, |a, cx| {
                            a.review_reply(&jid, &message_id, label.clone(), w, cx)
                        });
                    }
                })
                .child(
                    crate::components::parts::one_line()
                        .text_size(metrics.text_small())
                        .text_color(ink)
                        .child(crate::emoji::styled(button.label.clone())),
                )
        }))
}
