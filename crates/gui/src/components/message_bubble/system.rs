//! Rows nobody typed: call records, group changes, the encryption notice.
//!
//! Centred rather than sided, because they belong to the conversation rather
//! than to either person in it. No ticks, no avatar, no author colour.

use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Icon;
use rwhatsapp_core::{CallOutcome, CallRecord, SystemNotice};

use crate::app::WhatsAppApp;
use crate::components::ProductIcon;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// Official WhatsApp Desktop 1:1 in-chat call bubble (`WAWebMessageNotificationCallLog.react`).
pub fn render_call_record(
    record: CallRecord,
    peer_jid: String,
    message_id: String,
    time_label: SharedString,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let is_missed = record.is_missed_inbound();
    let product = cx.product();
    let is_dark = product.palette.is_dark();
    let bubble_bg = if record.is_outgoing {
        product.hsla(product.palette.message_sent)
    } else {
        product.hsla(product.palette.message_received)
    };
    let hover_bg = if is_dark {
        bubble_bg.blend(gpui::white().opacity(0.05))
    } else {
        bubble_bg.blend(gpui::black().opacity(0.04))
    };
    let inner_bg = if is_dark {
        gpui::black().opacity(0.22)
    } else {
        gpui::black().opacity(0.05)
    };
    let icon_circle_bg = if is_dark {
        gpui::white().opacity(0.08)
    } else {
        gpui::black().opacity(0.06)
    };
    let icon_color = if is_missed {
        gpui::Hsla::from(gpui::rgb(0xF15C6D))
    } else {
        cx.theme().foreground
    };

    let title = if is_missed {
        if record.is_video {
            "Missed video call"
        } else {
            "Missed voice call"
        }
    } else if record.is_video {
        "Video call"
    } else {
        "Voice call"
    };

    let subtitle = match record.outcome {
        CallOutcome::Completed(secs) if secs >= 60 => {
            let mins = secs / 60;
            let rem = secs % 60;
            if rem == 0 {
                format!("{mins} min")
            } else {
                format!("{mins} min {rem} sec")
            }
        }
        CallOutcome::Completed(secs) if secs > 0 => format!("{secs} sec"),
        CallOutcome::Completed(_) => "Answered".to_string(),
        CallOutcome::Declined => "Declined".to_string(),
        CallOutcome::Missed if record.is_outgoing => "No answer".to_string(),
        CallOutcome::Missed => "Click to call back".to_string(),
    };

    let is_video = record.is_video;

    div()
        .id(SharedString::from(format!("call-{message_id}")))
        .w(px(276.0))
        .flex()
        .flex_col()
        .p(px(6.0))
        .pb(px(5.0))
        .rounded(px(10.0))
        .bg(bubble_bg)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .on_click(move |_, _window, cx| {
            entity.update(cx, |app, cx| {
                app.start_call(peer_jid.clone(), is_video, cx);
            });
        })
        // Official WhatsApp inner rounded card holding the 40x40 icon circle + title + subtitle
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(12.0))
                .px(px(10.0))
                .py(px(10.0))
                .rounded(px(8.0))
                .bg(inner_bg)
                .child(
                    div()
                        .size(px(40.0))
                        .rounded_full()
                        .bg(icon_circle_bg)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(if is_video {
                                ProductIcon::WaVideocamFilled
                            } else {
                                ProductIcon::WaCallAccept
                            })
                            .size(px(18.0))
                            .text_color(icon_color),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(cx.theme().foreground)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(cx.theme().muted_foreground)
                                .child(subtitle),
                        ),
                ),
        )
        // Timestamp in bottom-right of outer bubble (1:1 with Official WhatsApp)
        .child(
            div()
                .w_full()
                .pt(px(4.0))
                .pr(px(4.0))
                .flex()
                .justify_end()
                .child(
                    div()
                        .text_size(metrics.chat_timestamp_size())
                        .text_color(cx.theme().muted_foreground)
                        .child(time_label),
                ),
        )
}

/// A group change, or anything else with a sentence and no author.
pub fn render_notice(text: String, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let pill_bg: gpui::Hsla = if cx.product().palette.is_dark() {
        gpui::rgb(0x1d1f1f).into()
    } else {
        cx.theme().popover
    };
    div()
        .px(metrics.space_lg())
        .py(metrics.space_sm())
        .rounded(metrics.radius_sm())
        .bg(pill_bg)
        .border_1()
        .border_color(cx.theme().border.opacity(0.6))
        .text_size(metrics.text_small())
        .text_color(cx.theme().muted_foreground)
        .text_center()
        .max_w(metrics.call_card_width_wide())
        .child(text)
}

/// The standing notice at the head of every conversation.
pub fn render_encryption_notice(metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let is_dark = cx.product().palette.is_dark();
    let (bg, ink): (gpui::Hsla, gpui::Hsla) = if is_dark {
        (gpui::rgb(0x1d1f1f).into(), gpui::rgb(0xffd279).into())
    } else {
        (gpui::rgb(0xfff0d4).into(), gpui::rgb(0x54656f).into())
    };
    div()
        .flex()
        .items_start()
        .gap(metrics.space_md())
        .px(metrics.space_lg())
        .py(metrics.space_md())
        .rounded(metrics.radius_lg())
        .bg(bg)
        .max_w(metrics.call_card_width_wide())
        .child(
            Icon::new(ProductIcon::Lock)
                .size(metrics.icon_small())
                .flex_shrink_0()
                .text_color(ink),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(metrics.text_small())
                .text_color(ink)
                .child(crate::tr!(
                    MessagesAreEndToEndEncryptedNobodyOutsideThisChatCanReadThem
                )),
        )
}

/// Route a notice to the row that draws it.
pub fn render_system_row(
    notice: &SystemNotice,
    peer_jid: String,
    message_id: String,
    time_label: SharedString,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> gpui::AnyElement {
    match notice {
        SystemNotice::Call(record) => render_call_record(
            *record,
            peer_jid,
            message_id,
            time_label,
            entity,
            metrics,
            cx,
        )
        .into_any_element(),
        SystemNotice::GroupMembership(event) => render_notice(
            crate::i18n::Language::current().membership(event),
            metrics,
            cx,
        )
        .into_any_element(),
        SystemNotice::GroupChanged(text) => {
            render_notice(text.clone(), metrics, cx).into_any_element()
        }
    }
}
