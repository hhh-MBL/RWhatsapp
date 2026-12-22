//! Connected audio call & official WhatsApp VoIP header/controls
//! (`CallViewHeader.xaml`, `AudioCallView.xaml`, `CallControlsView.xaml`, `VoipResources.xaml`).

use std::sync::Arc;

use gpui::{
    App, Entity, Hsla, InteractiveElement as _, IntoElement, ParentElement, Styled, div, px, rgb,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, IconName, Sizable as _};
use rwhatsapp_core::ActiveCall;

use crate::app::WhatsAppApp;
use crate::components::{Avatar, ProductIcon};
use crate::session::MediaCache;
use crate::theme::Metrics;

use super::ringing::{
    VOIP_ACCEPT_BG, VOIP_BG, VOIP_BTN_BG, VOIP_BTN_HOVER, VOIP_END_BG, VOIP_END_HOVER,
    voip_end_variant, voip_muted_variant, voip_surface_variant,
};

/// Official WhatsApp VoIP window header (`CallViewHeader.xaml`: 40px, `#0A1014`).
///
/// Shows the green WhatsApp icon + `RWhatsapp` on the left, optional
/// `End-to-end encrypted` lock badge centered, and window actions on the right.
pub fn voip_header(
    show_e2ee: bool,
    show_window_controls: bool,
    entity: Entity<WhatsAppApp>,
    maximized: bool,
    _cx: &App,
) -> impl IntoElement + use<> {
    let minimize_entity = entity.clone();
    let maximize_entity = entity.clone();
    let end_entity = entity;

    div()
        .debug_selector(|| "call-live-header".into())
        .w_full()
        .h(px(40.0))
        .flex_shrink_0()
        .bg(rgb(VOIP_BG))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        // Left: WhatsApp green badge + "RWhatsapp"
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .size(px(18.0))
                        .rounded_full()
                        .bg(rgb(VOIP_ACCEPT_BG))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(ProductIcon::WaCallAccept)
                                .size(px(10.0))
                                .text_color(gpui::white()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(gpui::white())
                        .child("RWhatsapp"),
                ),
        )
        // Center: End-to-end encrypted notice (during active/outgoing calls)
        .child(if show_e2ee {
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(px(11.0))
                .text_color(gpui::white().opacity(0.65))
                .child(
                    Icon::new(ProductIcon::Lock)
                        .size(px(11.0))
                        .text_color(gpui::white().opacity(0.65)),
                )
                .child("End-to-end encrypted")
                .into_any_element()
        } else {
            div().into_any_element()
        })
        // Right: window controls (`×` on incoming, minimize + maximize + `×` on active)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(if show_window_controls {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            Button::new("call-minimize")
                                .icon(ProductIcon::MinimizeCard)
                                .ghost()
                                .xsmall()
                                .text_color(gpui::white().opacity(0.8))
                                .tooltip(crate::tr!(Minimise))
                                .cursor_pointer()
                                .on_click(move |_, _window, cx| {
                                    minimize_entity
                                        .update(cx, |app, cx| app.set_call_minimized(true, cx));
                                }),
                        )
                        .child(
                            Button::new("call-maximize")
                                .icon(if maximized {
                                    IconName::Minimize
                                } else {
                                    IconName::Maximize
                                })
                                .ghost()
                                .xsmall()
                                .text_color(gpui::white().opacity(0.8))
                                .tooltip(if maximized {
                                    crate::tr!(RestoreCallView)
                                } else {
                                    crate::tr!(MaximizeCallView)
                                })
                                .cursor_pointer()
                                .on_click(move |_, _window, cx| {
                                    maximize_entity
                                        .update(cx, |app, cx| app.toggle_call_maximized(cx));
                                }),
                        )
                        .into_any_element()
                } else {
                    div().into_any_element()
                })
                .child(
                    Button::new("call-close")
                        .icon(IconName::Close)
                        .ghost()
                        .xsmall()
                        .text_color(gpui::white().opacity(0.85))
                        .tooltip(crate::tr!(EndCall))
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            end_entity.update(cx, |app, cx| app.hang_up(cx));
                        }),
                ),
        )
}

/// Kept for compatibility with `video.rs`.
pub fn live_header(
    _label: String,
    entity: Entity<WhatsAppApp>,
    _metrics: Metrics,
    maximized: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    voip_header(true, true, entity, maximized, cx)
}

pub fn active_audio(
    call: &ActiveCall,
    avatar_key: Option<String>,
    media: Option<Arc<dyn MediaCache>>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    asked_for_video: bool,
    camera_coming_on: bool,
    _maximized: bool,
    cx: &App,
) -> impl IntoElement + use<> {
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
                .pt(px(20.0))
                .pb(px(16.0))
                .child(
                    div()
                        .rounded_full()
                        .p(px(2.0))
                        .border_1()
                        .border_color(gpui::white().opacity(0.10))
                        .child(
                            Avatar::new(call.peer_jid.clone(), &call.peer_name, px(84.0))
                                .picture(avatar_key, media)
                                .on(Hsla::from(rgb(VOIP_BG))),
                        ),
                )
                .child(
                    div()
                        .mt(px(14.0))
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .text_center()
                        .child(call.peer_name.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(15.0))
                        .text_color(gpui::white().opacity(0.75))
                        .child(call.elapsed_label()),
                ),
        )
        .child(controls(
            call,
            entity,
            metrics,
            asked_for_video,
            camera_coming_on,
            cx,
        ))
}

/// Official WhatsApp active-call bottom control bar (`CallControlsView.xaml`).
pub(super) fn controls(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    _metrics: Metrics,
    asked: bool,
    coming_on: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let mute_entity = entity.clone();
    let camera_entity = entity.clone();
    let more_entity = entity.clone();
    let end_entity = entity;
    let muted = call.muted;
    let video_lit = asked || coming_on || call.video.local;
    let stroke = gpui::white().opacity(0.06);
    let dark_ink = Hsla::from(rgb(VOIP_BG));

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .p(px(14.0))
        // Video toggle
        .child(
            Button::new("call-video")
                .w(px(40.0))
                .h(px(40.0))
                .rounded_full()
                .custom(if video_lit {
                    voip_muted_variant(cx)
                } else {
                    voip_surface_variant(cx)
                })
                .bg(if video_lit {
                    gpui::white()
                } else {
                    Hsla::from(rgb(VOIP_BTN_BG))
                })
                .border_1()
                .border_color(stroke)
                .tooltip(if coming_on {
                    crate::tr!(TurningTheCameraOn)
                } else if asked {
                    crate::tr!(TheyAskedForVideoTurnTheCameraOn)
                } else {
                    crate::tr!(TurnTheCameraOn)
                })
                .cursor_pointer()
                .child(
                    Icon::new(if video_lit {
                        ProductIcon::WaVideocamFilled
                    } else {
                        ProductIcon::WaVideocamOffFilled
                    })
                    .size(px(20.0))
                    .text_color(if video_lit { dark_ink } else { gpui::white() }),
                )
                .on_click(move |_, _window, cx| {
                    camera_entity.update(cx, |app, cx| app.toggle_call_video(cx));
                }),
        )
        // Mic mute toggle (`#20272B` unmuted, `#FFFFFF` muted with dark icon)
        .child(
            Button::new("call-mute")
                .w(px(40.0))
                .h(px(40.0))
                .rounded_full()
                .custom(if muted {
                    voip_muted_variant(cx)
                } else {
                    voip_surface_variant(cx)
                })
                .bg(if muted {
                    gpui::white()
                } else {
                    Hsla::from(rgb(VOIP_BTN_BG))
                })
                .border_1()
                .border_color(stroke)
                .tooltip(if muted {
                    crate::tr!(Unmute)
                } else {
                    crate::tr!(Mute)
                })
                .cursor_pointer()
                .child(
                    Icon::new(if muted {
                        ProductIcon::WaMicOffFilled
                    } else {
                        ProductIcon::WaMicFilled
                    })
                    .size(if muted { px(18.0) } else { px(24.0) })
                    .text_color(if muted { dark_ink } else { gpui::white() }),
                )
                .on_click(move |_, _window, cx| {
                    mute_entity.update(cx, |app, cx| app.toggle_call_muted(cx));
                }),
        )
        // Add participant (disabled until group VoIP lands)
        .child(
            Button::new("call-add")
                .w(px(40.0))
                .h(px(40.0))
                .rounded_full()
                .custom(voip_surface_variant(cx))
                .bg(rgb(VOIP_BTN_BG))
                .border_1()
                .border_color(stroke)
                .tooltip(crate::tr!(GroupCallsAreNotSupportedYet))
                .disabled(true)
                .child(
                    Icon::new(ProductIcon::WaCallAddPerson)
                        .size(px(18.0))
                        .text_color(gpui::white().opacity(0.45)),
                ),
        )
        // More / audio devices
        .child(
            Button::new("call-audio-device")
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
        // Red End Call pill (`60×40`, `CornerRadius="20"`, `#D5382F`)
        .child(
            Button::new("call-end")
                .w(px(60.0))
                .h(px(40.0))
                .rounded(px(20.0))
                .custom(voip_end_variant(cx))
                .bg(rgb(VOIP_END_BG))
                .hover(|s| s.bg(rgb(VOIP_END_HOVER)))
                .tooltip(crate::tr!(EndCall))
                .cursor_pointer()
                .child(
                    Icon::new(ProductIcon::WaCallEnd)
                        .size(px(22.0))
                        .text_color(gpui::white()),
                )
                .on_click(move |_, _window, cx| {
                    end_entity.update(cx, |app, cx| app.hang_up(cx));
                }),
        )
}
