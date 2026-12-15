//! The window's destinations.
//!
//! Chats, Status, Channels and Communities share the same navigation on both targets.
//!
//! One list of destinations, drawn along whichever axis there is room for: a
//! strip down the side of a window, a bar across the foot of a phone. The
//! axis follows the responsive layout.

use gpui::prelude::*;
use gpui::{App, Entity, IntoElement, ParentElement, Styled, div};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Icon, Selectable as _};

use crate::app::{Destination, UpdateState, WhatsAppApp};
use crate::components::chat_list::AccountSummary;
use crate::components::{Avatar, parts};
use crate::responsive::ResponsiveLayout;
use crate::theme::{ActiveProductTheme as _, Metrics};

pub fn render_nav_rail(
    current: Destination,
    calls_open: bool,
    unread: [usize; 4],
    account: Option<AccountSummary>,
    update_state: &UpdateState,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let is_mobile = layout.is_mobile();
    let target = if is_mobile {
        metrics.touch_target()
    } else {
        metrics.avatar_header()
    };
    // WhatsApp Desktop 2026 `--navbar-width: 64px` (scaled with rem).
    let thickness = if is_mobile {
        target + metrics.space_lg()
    } else {
        target + metrics.space_xxl()
    };
    let palette = &cx.product().palette;
    let rail_bg = if palette.is_dark() {
        cx.product()
            .hsla(palette.sidebar.mix(palette.secondary, 0.45))
    } else {
        cx.theme().secondary
    };
    let settings_entity = entity.clone();
    let update_entity = entity.clone();
    let (update_tooltip, update_color, show_update_dot) = match update_state {
        UpdateState::Idle => (
            format!("Check for updates (v{})", crate::app::updater::current_version()),
            cx.theme().muted_foreground,
            false,
        ),
        UpdateState::Checking => (
            "Checking for updates...".to_owned(),
            cx.theme().muted_foreground,
            false,
        ),
        UpdateState::UpToDate => (
            format!("Up to date (v{}) — click to check again", crate::app::updater::current_version()),
            cx.theme().muted_foreground,
            false,
        ),
        UpdateState::Available { version, .. } => (
            format!("Update available: {version} — click to install & restart"),
            cx.theme().primary,
            true,
        ),
        UpdateState::Downloading { version } => (
            format!("Downloading update {version}..."),
            cx.theme().primary,
            false,
        ),
        UpdateState::Error(err) => (
            format!("Update check failed: {err} — click to retry"),
            cx.theme().danger,
            false,
        ),
    };

    let base = div()
        .tab_group()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .bg(rail_bg)
        .border_color(cx.theme().border);

    let base = if is_mobile {
        base.w_full()
            .h(thickness)
            .flex_row()
            .justify_center()
            .border_t_1()
    } else {
        base.h_full()
            .w(thickness)
            .flex_col()
            .justify_start()
            .pt(metrics.space_md() + metrics.space_xxs())
            .pb(metrics.space_lg())
            .border_r_1()
    };

    let shortcut = |id: &'static str,
                    icon: crate::components::ProductIcon,
                    kind: crate::app::Panel| {
        let target_entity = entity.clone();
        Button::new(id)
            .ghost()
            .selected(kind == crate::app::Panel::Calls && calls_open)
            .size(target)
            .rounded_full()
            .p_0()
            .tooltip(kind.title())
            .accessibility_label(kind.title())
            .child(Icon::new(icon).size(metrics.toolbar_glyph()).text_color(
                if kind == crate::app::Panel::Calls && calls_open {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                },
            ))
            .on_click(move |_, w, cx| target_entity.update(cx, |a, cx| a.open_panel(kind, w, cx)))
    };
    base.children(
        Destination::ALL
            .into_iter()
            .zip(unread)
            .map(|(destination, badge)| {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(render_destination(
                        destination,
                        destination == current && !calls_open,
                        badge,
                        target,
                        entity.clone(),
                        metrics,
                        cx,
                    ))
                    .when(!is_mobile && destination == Destination::Chats, |el| {
                        el.gap(metrics.space_sm()).child(shortcut(
                            "rail-calls",
                            if calls_open {
                                crate::components::ProductIcon::Calls
                            } else {
                                crate::components::ProductIcon::Phone
                            },
                            crate::app::Panel::Calls,
                        ))
                    })
            }),
    )
    .when(!is_mobile, |el| {
        el.child(
            div()
                .mt_auto()
                .flex()
                .flex_col()
                .items_center()
                .gap(metrics.space_md())
                .child(shortcut(
                    "rail-media",
                    crate::components::ProductIcon::Gallery,
                    crate::app::Panel::Media,
                ))
                .child(
                    div()
                        .relative()
                        .child(
                            Button::new("rail-update-app")
                                .ghost()
                                .size(target)
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .tooltip(update_tooltip.clone())
                                .accessibility_label(update_tooltip)
                                .cursor_pointer()
                                .child(
                                    Icon::new(crate::components::ProductIcon::ArrowUpCircle)
                                        .size(metrics.toolbar_glyph())
                                        .text_color(update_color),
                                )
                                .on_click(move |_, _window, cx| {
                                    update_entity.update(cx, |app, cx| {
                                        app.trigger_update_action(cx);
                                    });
                                }),
                        )
                        .when(show_update_dot, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(gpui::px(5.0))
                                    .right(gpui::px(5.0))
                                    .size(gpui::px(8.0))
                                    .rounded_full()
                                    .bg(cx.theme().primary),
                            )
                        }),
                )
                .child(
                    Button::new("rail-open-settings")
                        .ghost()
                        .size(target)
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(crate::tr!(Settings))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            settings_entity.update(cx, |app, cx| app.open_settings(window, cx));
                        })
                        .child(
                            Icon::new(crate::components::ProductIcon::Settings)
                                .size(metrics.icon())
                                .text_color(parts::subtle(cx)),
                        ),
                )
                .children(account.map(|account| {
                    let status_color = if account.is_healthy {
                        cx.theme().primary
                    } else {
                        cx.theme().warning
                    };
                    let profile = entity.clone();
                    div()
                        .id("rail-profile")
                        .cursor_pointer()
                        .on_click(move |_, w, cx| {
                            profile
                                .update(cx, |a, cx| a.open_panel(crate::app::Panel::Profile, w, cx))
                        })
                        .relative()
                        .flex_shrink_0()
                        .child(
                            Avatar::new(
                                account.name.clone(),
                                &account.name,
                                metrics.avatar_inline(),
                            )
                            .on(rail_bg),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .right_0()
                                .size(metrics.space_md())
                                .rounded_full()
                                .border_2()
                                .border_color(rail_bg)
                                .bg(status_color),
                        )
                })),
        )
    })
}

/// One destination. It selects where the window is, the way a chat row selects
/// a conversation, and the selected one stays visibly selected — which is what
/// `Button::selected` carries.
#[allow(clippy::too_many_arguments)]
fn render_destination(
    destination: Destination,
    is_current: bool,
    badge: usize,
    // What the rail sized itself for: a finger below the breakpoint, an icon
    // above it.
    target: gpui::Pixels,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let icon: Icon = match destination {
        Destination::Chats => crate::components::ProductIcon::MessageSquare.into(),
        Destination::Status => crate::components::ProductIcon::CircleDashed.into(),
        Destination::Channels => crate::components::ProductIcon::Channels.into(),
        Destination::Communities => crate::components::ProductIcon::Users.into(),
    };

    // A `Button`: destinations need keyboard activation and a focus ring.
    // This is the only route to each list, so a
    // pointer-only rail would put a whole destination out of reach of the
    // keyboard — and the focus ring the theme defines is drawn by the
    // library's controls, not by anything hand-rolled.
    let button = Button::new(destination.id())
        .ghost()
        .selected(is_current)
        .toggled(is_current)
        .accessibility_id(destination.id())
        .accessibility_label(destination.label())
        .debug_selector(move || destination.id().into())
        .relative()
        .size(target)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .tooltip(destination.label())
        .when(is_current, |el| el.bg(cx.theme().list_active))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| app.set_destination(destination, window, cx));
        })
        .child(
            icon.size(metrics.toolbar_glyph())
                .text_color(if is_current {
                    cx.theme().foreground
                } else {
                    parts::subtle(cx)
                }),
        );

    // Button clips its internal content to the icon box. Keep the badge beside
    // it so all digits survive on compact desktop buttons too.
    div()
        .relative()
        .size(target)
        .flex_shrink_0()
        .child(button)
        .when(badge > 0, |el| {
            el.child(
                div()
                    .id(gpui::SharedString::from(format!(
                        "nav-badge-{}",
                        destination.id()
                    )))
                    .debug_selector(move || format!("nav-badge-{}", destination.id()))
                    .absolute()
                    .whitespace_nowrap()
                    .top(metrics.space_xxs())
                    .right(metrics.space_xxs())
                    .rounded_full()
                    .border_2()
                    .border_color(if cx.product().palette.is_dark() {
                        let p = &cx.product().palette;
                        cx.product().hsla(p.sidebar.mix(p.secondary, 0.45))
                    } else {
                        cx.theme().secondary
                    })
                    .bg(cx.theme().primary)
                    .map(|el| {
                        if matches!(destination, Destination::Chats) || badge >= 10 {
                            el.w(if badge >= 10 {
                                metrics.unread_diameter() + metrics.space_sm()
                            } else {
                                metrics.unread_diameter()
                            })
                            .h(metrics.unread_diameter())
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_size(metrics.text_micro())
                            .line_height(metrics.text_micro() + metrics.space_xxs())
                            .text_color(cx.theme().primary_foreground)
                            .child(
                                div()
                                    .id("nav-badge-label")
                                    .debug_selector(|| "nav-badge-label".into())
                                    .child(if badge > 99 {
                                        "99+".to_string()
                                    } else {
                                        badge.to_string()
                                    }),
                            )
                        } else {
                            el.size(metrics.space_lg())
                                .top(metrics.space_xxs())
                                .right(metrics.space_xxs())
                        }
                    }),
            )
        })
}
