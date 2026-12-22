//! Incoming and outgoing call views — 1:1 mirror of official WhatsApp Desktop
//! (`NotificationStateView.xaml`, `NotificationControlsView.xaml`, `VoipResources.xaml`).

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, Entity, Hsla, InteractiveElement, IntoElement, ParentElement,
    Styled, div, px, rgb,
};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use rwhatsapp_core::{IncomingCall, OutgoingCall};

use crate::app::WhatsAppApp;
use crate::components::{Avatar, ProductIcon};
use crate::session::MediaCache;
use crate::theme::Metrics;

/// Official WhatsApp VoIP colors from `VoipResources.xaml` & `NotificationStateView.xaml`.
pub(super) const VOIP_BG: u32 = 0x0A1014;
pub(super) const VOIP_CONTENT_BG: u32 = 0x12181C;
pub(super) const VOIP_BTN_BG: u32 = 0x20272B;
pub(super) const VOIP_BTN_HOVER: u32 = 0x2B3439;
pub(super) const VOIP_BTN_ACTIVE: u32 = 0x343F45;
pub(super) const VOIP_ACCEPT_BG: u32 = 0x24CB63;
pub(super) const VOIP_ACCEPT_HOVER: u32 = 0x20B859;
pub(super) const VOIP_ACCEPT_ACTIVE: u32 = 0x1CA24E;
pub(super) const VOIP_END_BG: u32 = 0xD5382F;
pub(super) const VOIP_END_HOVER: u32 = 0xBF2E26;
pub(super) const VOIP_END_ACTIVE: u32 = 0xA8261F;

pub(super) fn voip_surface_variant(cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(Hsla::from(rgb(VOIP_BTN_BG)))
        .foreground(gpui::white())
        .hover(Hsla::from(rgb(VOIP_BTN_HOVER)))
        .active(Hsla::from(rgb(VOIP_BTN_ACTIVE)))
}

pub(super) fn voip_muted_variant(cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(gpui::white())
        .foreground(Hsla::from(rgb(VOIP_BG)))
        .hover(gpui::white().opacity(0.9))
        .active(gpui::white().opacity(0.8))
}

pub(super) fn voip_accept_variant(cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(Hsla::from(rgb(VOIP_ACCEPT_BG)))
        .foreground(Hsla::from(rgb(VOIP_BG)))
        .hover(Hsla::from(rgb(VOIP_ACCEPT_HOVER)))
        .active(Hsla::from(rgb(VOIP_ACCEPT_ACTIVE)))
}

pub(super) fn voip_end_variant(cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(Hsla::from(rgb(VOIP_END_BG)))
        .foreground(gpui::white())
        .hover(Hsla::from(rgb(VOIP_END_HOVER)))
        .active(Hsla::from(rgb(VOIP_END_ACTIVE)))
}

/// Incoming 1:1 call — exact layout of `NotificationStateView.xaml` + `NotificationControlsView.xaml`.
pub fn incoming(
    call: &IncomingCall,
    avatar_key: Option<String>,
    media: Option<Arc<dyn MediaCache>>,
    pre_answer_muted: bool,
    entity: Entity<WhatsAppApp>,
    _metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let accept_entity = entity.clone();
    let decline_entity = entity.clone();
    let mute_entity = entity.clone();
    let more_entity = entity;

    let call_type = if call.is_video {
        "Video call"
    } else {
        "Voice call"
    };
    let dark_ink = Hsla::from(rgb(VOIP_BG));
    let stroke = gpui::white().opacity(0.06);

    div()
        .flex()
        .flex_col()
        .w_full()
        .min_h(px(400.0))
        .bg(rgb(VOIP_BG))
        // Center caller avatar, name/number, and "Voice call" / "Video call"
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(24.0))
                .pt(px(28.0))
                .pb(px(16.0))
                .child(ringing_avatar(
                    "call-incoming-ring",
                    call.caller_jid.clone(),
                    &call.caller_name,
                    px(68.0),
                    avatar_key,
                    media,
                    Hsla::from(rgb(VOIP_ACCEPT_BG)),
                ))
                .child(
                    div()
                        .mt(px(12.0))
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .text_center()
                        .child(call.caller_name.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .text_color(gpui::white().opacity(0.8))
                        .text_center()
                        .child(call_type),
                ),
        )
        // Centered 40×40 pre-answer mic mute button (`VoiceOnlyMicMuteBUtton`)
        .child(
            div()
                .w_full()
                .flex()
                .justify_center()
                .pb(px(12.0))
                .child(
                    Button::new("call-incoming-mic")
                        .w(px(40.0))
                        .h(px(40.0))
                        .rounded_full()
                        .custom(if pre_answer_muted {
                            voip_muted_variant(cx)
                        } else {
                            voip_surface_variant(cx)
                        })
                        .bg(if pre_answer_muted {
                            gpui::white()
                        } else {
                            Hsla::from(rgb(VOIP_BTN_BG))
                        })
                        .hover(move |s| {
                            s.bg(if pre_answer_muted {
                                gpui::white().opacity(0.9)
                            } else {
                                Hsla::from(rgb(VOIP_BTN_HOVER))
                            })
                        })
                        .border_1()
                        .border_color(stroke)
                        .tooltip(if pre_answer_muted {
                            crate::tr!(Unmute)
                        } else {
                            crate::tr!(Mute)
                        })
                        .cursor_pointer()
                        .child(
                            Icon::new(if pre_answer_muted {
                                ProductIcon::WaMicOffFilled
                            } else {
                                ProductIcon::WaMicFilled
                            })
                            .size(px(24.0))
                            .text_color(if pre_answer_muted {
                                dark_ink
                            } else {
                                gpui::white()
                            }),
                        )
                        .on_click(move |_, _window, cx| {
                            mute_entity.update(cx, |app, cx| app.toggle_call_muted(cx));
                        }),
                ),
        )
        // Bottom 3-column pill bar (`NotificationControlsView.xaml`: [60px] [*] [60px])
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(8.0))
                .p(px(12.0))
                .child(
                    Button::new("call-incoming-more")
                        .w(px(60.0))
                        .h(px(40.0))
                        .rounded(px(20.0))
                        .custom(voip_surface_variant(cx))
                        .bg(rgb(VOIP_BTN_BG))
                        .hover(|s| s.bg(rgb(VOIP_BTN_HOVER)))
                        .border_1()
                        .border_color(stroke)
                        .tooltip("Audio & video settings")
                        .cursor_pointer()
                        .child(
                            Icon::new(ProductIcon::More)
                                .size(px(18.0))
                                .text_color(gpui::white()),
                        )
                        .on_click(move |_, window, cx| {
                            more_entity.update(cx, |app, cx| app.open_settings(window, cx));
                        }),
                )
                .child(
                    Button::new("call-accept")
                        .flex_1()
                        .h(px(40.0))
                        .rounded(px(20.0))
                        .custom(voip_accept_variant(cx))
                        .bg(rgb(VOIP_ACCEPT_BG))
                        .hover(|s| s.bg(rgb(VOIP_ACCEPT_HOVER)))
                        .tooltip(crate::tr!(Accept))
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(8.0))
                                .child(
                                    Icon::new(if call.is_video {
                                        ProductIcon::WaVideocamFilled
                                    } else {
                                        ProductIcon::WaCallAccept
                                    })
                                    .size(px(16.0))
                                    .text_color(dark_ink),
                                )
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(dark_ink)
                                        .child(crate::tr!(Accept)),
                                ),
                        )
                        .on_click(move |_, _window, cx| {
                            accept_entity.update(cx, |app, cx| app.accept_call(cx));
                        }),
                )
                .child(
                    Button::new("call-decline")
                        .w(px(60.0))
                        .h(px(40.0))
                        .rounded(px(20.0))
                        .custom(voip_end_variant(cx))
                        .bg(rgb(VOIP_END_BG))
                        .hover(|s| s.bg(rgb(VOIP_END_HOVER)))
                        .tooltip(crate::tr!(Decline))
                        .cursor_pointer()
                        .child(
                            Icon::new(ProductIcon::WaCallEnd)
                                .size(px(22.0))
                                .text_color(gpui::white()),
                        )
                        .on_click(move |_, _window, cx| {
                            decline_entity.update(cx, |app, cx| app.decline_call(cx));
                        }),
                ),
        )
}

/// Outgoing 1:1 call — matches `AudioCallView.xaml` + `CallControlsView.xaml`.
pub fn outgoing(
    call: &OutgoingCall,
    avatar_key: Option<String>,
    media: Option<Arc<dyn MediaCache>>,
    entity: Entity<WhatsAppApp>,
    _metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let cancel_entity = entity.clone();
    let more_entity = entity;
    let status = crate::i18n::Language::current().outgoing_status(call.state);
    let stroke = gpui::white().opacity(0.06);

    div()
        .flex()
        .flex_col()
        .w_full()
        .min_h(px(400.0))
        .bg(rgb(VOIP_BG))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(24.0))
                .pt(px(28.0))
                .pb(px(16.0))
                .child(ringing_avatar(
                    "call-outgoing-ring",
                    call.recipient_jid.clone(),
                    &call.recipient_name,
                    px(76.0),
                    avatar_key,
                    media,
                    Hsla::from(rgb(VOIP_ACCEPT_BG)),
                ))
                .child(
                    div()
                        .mt(px(14.0))
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .text_center()
                        .child(call.recipient_name.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(gpui::white().opacity(0.75))
                        .text_center()
                        .child(status),
                ),
        )
        .child(
            div()
                .debug_selector(|| "call-cancel".into())
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .p(px(14.0))
                .child(
                    Button::new("call-outgoing-more")
                        .w(px(40.0))
                        .h(px(40.0))
                        .rounded_full()
                        .custom(voip_surface_variant(cx))
                        .bg(rgb(VOIP_BTN_BG))
                        .hover(|s| s.bg(rgb(VOIP_BTN_HOVER)))
                        .border_1()
                        .border_color(stroke)
                        .tooltip("Audio & video settings")
                        .cursor_pointer()
                        .child(
                            Icon::new(ProductIcon::More)
                                .size(px(18.0))
                                .text_color(gpui::white()),
                        )
                        .on_click(move |_, window, cx| {
                            more_entity.update(cx, |app, cx| app.open_settings(window, cx));
                        }),
                )
                .child(
                    Button::new("call-cancel")
                        .w(px(64.0))
                        .h(px(40.0))
                        .rounded(px(20.0))
                        .custom(voip_end_variant(cx))
                        .bg(rgb(VOIP_END_BG))
                        .hover(|s| s.bg(rgb(VOIP_END_HOVER)))
                        .tooltip(crate::tr!(Cancel))
                        .cursor_pointer()
                        .child(
                            Icon::new(ProductIcon::WaCallEnd)
                                .size(px(22.0))
                                .text_color(gpui::white()),
                        )
                        .on_click(move |_, _window, cx| {
                            cancel_entity.update(cx, |app, cx| app.hang_up(cx));
                        }),
                ),
        )
}

/// Caller avatar with a subtle GPU-driven WhatsApp ringing pulse halo.
fn ringing_avatar(
    anim_id: &'static str,
    jid: String,
    name: &str,
    size: gpui::Pixels,
    avatar_key: Option<String>,
    media: Option<Arc<dyn MediaCache>>,
    ring_color: Hsla,
) -> impl IntoElement + use<> {
    let outer = size + px(24.0);
    div()
        .relative()
        .size(outer)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .rounded_full()
                .border_2()
                .border_color(ring_color)
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(1700)).repeat(),
                    move |el, delta| {
                        let pad = size + px(2.0 + 20.0 * delta);
                        let alpha = (1.0 - delta).powf(1.4) * 0.45;
                        el.size(pad).opacity(alpha)
                    },
                ),
        )
        .child(
            div()
                .rounded_full()
                .p(px(1.0))
                .border_1()
                .border_color(gpui::white().opacity(0.12))
                .child(
                    Avatar::new(jid, name, size)
                        .picture(avatar_key, media)
                        .on(Hsla::from(rgb(VOIP_BG))),
                ),
        )
}
