//! The All / Unread / Groups filter row.

use gpui::{App, Entity, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};
use gpui_component::ActiveTheme as _;
use gpui_component::IconName;
use gpui_component::Selectable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};

use crate::app::{ChatFilter, WhatsAppApp};
use crate::theme::{ActiveProductTheme as _, Metrics};

/// The filter chips above the list.
///
pub fn render_filters(
    active: ChatFilter,
    unread_count: usize,
    wide: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .flex()
        .gap(metrics.space_md())
        .px(metrics.sidebar_gutter())
        .pb(metrics.space_lg() + metrics.space_xxs())
        .children(
            [ChatFilter::All, ChatFilter::Unread, ChatFilter::Favorites]
                .into_iter()
                .filter(move |f| wide || *f != ChatFilter::Favorites)
                .map(|filter| {
                    // Only Unread carries a count: it is the one whose number tells
                    // you whether pressing it is worth anything.
                    let count = (filter == ChatFilter::Unread).then_some(unread_count);
                    render_chip(filter, count, filter == active, entity.clone(), metrics, cx)
                }),
        )
        .child(
            Button::new("other-chat-filters")
                .icon(IconName::ChevronDown)
                .ghost()
                .h(gpui::px(28.0))
                .px(gpui::px(9.0))
                .rounded_full()
                .border_1()
                .border_color(cx.theme().border)
                .selected(
                    matches!(active, ChatFilter::Groups | ChatFilter::Archived)
                        || (!wide && active == ChatFilter::Favorites),
                )
                .dropdown_menu(move |menu, _, _| {
                    [
                        ChatFilter::Favorites,
                        ChatFilter::Groups,
                        ChatFilter::Archived,
                    ]
                    .into_iter()
                    .filter(|f| !wide || *f != ChatFilter::Favorites)
                    .fold(menu, |menu, filter| {
                        let entity = entity.clone();
                        menu.item(
                            PopupMenuItem::new(filter.label()).on_click(move |_, _, cx| {
                                entity.update(cx, |app, cx| app.set_chat_filter(filter, cx));
                            }),
                        )
                    })
                }),
        )
}

fn render_chip(
    filter: ChatFilter,
    count: Option<usize>,
    is_selected: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let primary = cx.theme().primary;
    let is_dark = cx.product().palette.is_dark();
    let selected_bg: gpui::Hsla = if is_dark {
        gpui::rgb(0x103529).into()
    } else {
        gpui::rgb(0xd9fdd3).into()
    };
    let selected_fg: gpui::Hsla = if is_dark {
        gpui::rgb(0xd9fdd3).into()
    } else {
        gpui::rgb(0x15603e).into()
    };

    Button::new(SharedString::from(format!("filter-{}", filter.id())))
        .ghost()
        .selected(is_selected)
        .h(gpui::px(28.0))
        .px(gpui::px(12.0))
        .rounded_full()
        .border_1()
        .flex()
        .items_center()
        .gap(metrics.space_xs())
        .flex_shrink_0()
        .text_size(metrics.chat_preview_size())
        .font_weight(gpui::FontWeight::MEDIUM)
        .map(|el| {
            if is_selected {
                el.bg(selected_bg)
                    .border_color(primary.opacity(0.35))
                    .text_color(selected_fg)
                    .font_weight(gpui::FontWeight::MEDIUM)
            } else {
                el.border_color(cx.theme().border)
                    .text_color(cx.theme().muted_foreground)
            }
        })
        .child(filter.label())
        .children(count.filter(|c| *c > 0).map(|count| {
            div()
                .text_size(metrics.text_meta())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(if is_selected {
                    selected_fg
                } else {
                    cx.theme().muted_foreground
                })
                .child(count.to_string())
        }))
        .cursor_pointer()
        .on_click(move |_, _window, cx| {
            entity.update(cx, |app, cx| app.set_chat_filter(filter, cx));
        })
}
