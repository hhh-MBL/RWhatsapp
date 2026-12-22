//! One conversation in the sidebar list.
//!
//! A row is a surface, not a command: it selects a conversation rather than
//! running an action, so it stays a clickable `div` and the selection itself
//! is what carries the state. Everything it draws is decided in
//! [`crate::app::ChatRow`]; this file only lays it out.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div,
};
use gpui_component::ActiveTheme as _;
use gpui_component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_component::{Icon, IconName};

use crate::app::{ChatOpen, ChatRow, Preview, PreviewGlyph, Unread, WhatsAppApp};
use crate::components::parts;
use crate::components::{ProductIcon, status_ticks};
use crate::responsive::ResponsiveLayout;
use crate::utils::format_list_time;

use super::Avatar;

pub fn render_chat_item(
    row: &ChatRow,
    is_selected: bool,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    media: Option<Arc<dyn crate::session::MediaCache>>,
    cx: &App,
    // `use<>`: the element reads colours out of the theme but retains nothing
    // borrowed from `cx`, so it must not inherit its lifetime — the virtual
    // list builds rows inside a closure holding `&mut Context`.
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let jid = row.jid.clone();
    let name: SharedString = row.name.clone().into();
    let has_unread = row.has_unread();
    let toggle_jid = row.jid.clone();
    let toggle_entity = entity.clone();
    let favorite_entity = entity.clone();
    let favorite_jid = jid.clone();

    // The row's own ground, which the avatar's badge rings itself in.
    let ground = if is_selected {
        cx.theme().list_active
    } else {
        cx.theme().sidebar
    };

    div()
        .id(SharedString::from(format!("chat-{jid}")))
        .debug_selector(|| "chat-row".into())
        .w_full()
        .h(layout.chat_item_height())
        .flex()
        .items_center()
        .gap(metrics.chat_avatar_gap())
        .px(metrics.chat_row_padding_x())
        .rounded(metrics.space_lg())
        .relative()
        .cursor_pointer()
        .when(is_selected, |el| el.bg(cx.theme().list_active))
        .when(!is_selected, |el| {
            let hover = cx.theme().list_hover;
            el.hover(move |s| s.bg(hover))
        })
        .when(row.tree_depth > 0, |el| {
            el.pl(metrics.chat_row_padding_x() + metrics.space_xl())
        })
        .on_click(move |_, window, cx| {
            entity.update(cx, |this, cx| {
                this.select_chat(jid.clone(), ChatOpen::ToCompose, window, cx)
            });
        })
        .when(row.community_toggle_visible, |el| {
            let hover = cx.theme().list_hover;
            el.child(
                div()
                    .id(SharedString::from(format!("community-toggle-{}", row.jid)))
                    .w(metrics.icon_small())
                    .h(metrics.icon_small())
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .rounded(metrics.radius_sm())
                    .hover(move |style| style.bg(hover))
                    .child(
                        Icon::new(if row.community_expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(metrics.icon_small())
                        .text_color(parts::subtle(cx)),
                    )
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        toggle_entity.update(cx, |this, cx| this.toggle_community(&toggle_jid, cx));
                    }),
            )
        })
        .child(
            Avatar::new(row.jid.clone(), &row.name, layout.avatar_size())
                .group(row.is_group)
                .picture(row.avatar_key.clone(), media)
                .on(ground),
        )
        .child(
            parts::detail_stack()
                .gap(metrics.space_xs())
                .child(render_name_row(row, name, has_unread, metrics, cx))
                .child(render_preview_row(row, has_unread, metrics, cx)),
        )
        .context_menu(move |menu, _, cx| {
            let entity = favorite_entity.clone();
            let jid = favorite_jid.clone();
            #[cfg(windows)]
            let menu=menu.menu(if crate::i18n::Language::current()==crate::i18n::Language::Hebrew {"כלי RWhatsapp"} else {"RWhatsapp tools"},Box::new(crate::app::ChatTools{jid:jid.clone().into(),id:Default::default()}));
            let label = if entity.read(cx).is_chat_favorite(&jid) {
                crate::tr!(RemoveChatFavorite)
            } else {
                crate::tr!(AddChatFavorite)
            };
            use rwhatsapp_ipc::wire::request::ClientRequest as Req;
            let app = entity.read(cx);
            let Some(chat) = app.chat_named(&jid) else {
                return menu;
            };
            let pin = chat.pinned_at.is_none();
            let archive = !chat.archived;
            let mute = !chat
                .muted_until
                .is_some_and(|t| t > rwhatsapp_core::time::now_utc());
            let read = chat.manually_unread || chat.unread_count > 0;
            let action = |label: &'static str, req: Req| {
                let target = entity.clone();
                PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    target.update(cx, |app, cx| app.chat_command(req.clone(), cx))
                })
            };
            let menu = menu
                .item(action(
                    if pin { "Pin chat" } else { "Unpin chat" },
                    Req::PinChat {
                        chat_jid: jid.clone(),
                        pin,
                    },
                ))
                .item(action(
                    if archive {
                        "Archive chat"
                    } else {
                        "Unarchive chat"
                    },
                    Req::ArchiveChat {
                        chat_jid: jid.clone(),
                        archive,
                    },
                ));
            let menu = if mute {
                menu.item(action(
                    "Mute for 8 hours",
                    Req::MuteChat {
                        chat_jid: jid.clone(),
                        mute_duration_seconds: Some(8 * 3600),
                    },
                ))
                .item(action(
                    "Mute for 1 week",
                    Req::MuteChat {
                        chat_jid: jid.clone(),
                        mute_duration_seconds: Some(7 * 86_400),
                    },
                ))
                .item(action(
                    "Mute always",
                    Req::MuteChat {
                        chat_jid: jid.clone(),
                        mute_duration_seconds: Some(0),
                    },
                ))
            } else {
                menu.item(action(
                    "Unmute notifications",
                    Req::MuteChat {
                        chat_jid: jid.clone(),
                        mute_duration_seconds: None,
                    },
                ))
            };
            let menu = menu
                .item(action(
                    if read {
                        "Mark as read"
                    } else {
                        "Mark as unread"
                    },
                    if read {
                        Req::MarkRead {
                            chat_jid: jid.clone(),
                            through_message_id: chat.messages.last().map(|m| m.id.clone()),
                        }
                    } else {
                        Req::MarkUnread {
                            chat_jid: jid.clone(),
                        }
                    },
                ));
            menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                entity.update(cx, |app, cx| app.toggle_chat_favorite(&jid, cx));
            }))
        })
}

fn render_name_row(
    row: &ChatRow,
    name: SharedString,
    has_unread: bool,
    metrics: crate::theme::Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_baseline()
        .gap(metrics.space_md())
        .min_w_0()
        .child(
            parts::one_line()
                .flex_1()
                .min_w_0()
                .text_size(metrics.chat_title_size())
                .line_height(metrics.chat_title_line_height())
                .text_color(if row.hierarchy_context {
                    cx.theme().muted_foreground
                } else {
                    cx.theme().foreground
                })
                .font_weight(if has_unread {
                    gpui::FontWeight::MEDIUM
                } else {
                    gpui::FontWeight::NORMAL
                })
                .when(
                    row.is_group && super::text_direction::is_rtl(&name),
                    Styled::text_right,
                )
                .children(row.disambiguator.as_ref().map(|ordinal| {
                    div()
                        .flex_shrink_0()
                        .text_color(cx.theme().primary)
                        .child(format!("#{ordinal}"))
                }))
                .child(crate::emoji::styled(name)),
        )
        .children(row.timestamp.map(|timestamp| {
            div()
                .flex_shrink_0()
                .text_size(metrics.chat_timestamp_size())
                .line_height(metrics.chat_timestamp_line_height())
                .when(has_unread, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
                .text_color(if has_unread {
                    cx.theme().primary
                } else {
                    parts::subtle(cx)
                })
                .child(format_list_time(&timestamp))
        }))
}

fn render_preview_row(
    row: &ChatRow,
    has_unread: bool,
    metrics: crate::theme::Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .min_w_0()
        .children(None::<gpui::AnyElement>)
        .child(render_preview(&row.preview, row.is_group, metrics, cx))
        .children(
            row.muted_until
                .filter(|until| *until > rwhatsapp_core::time::now_utc())
                .map(|_| {
                    Icon::new(ProductIcon::BellOff)
                        .size(metrics.icon_small())
                        .flex_shrink_0()
                        .text_color(parts::subtle(cx))
                }),
        )
        .children(row.pinned.then(|| {
            Icon::new(ProductIcon::Pin)
                .size(metrics.icon())
                .flex_shrink_0()
                .text_color(parts::subtle(cx))
        }))
        .children(render_unread(
            &row.jid,
            &row.unread,
            has_unread,
            metrics,
            cx,
        ))
}

fn render_preview(
    preview: &Preview,
    is_group: bool,
    metrics: crate::theme::Metrics,
    cx: &App,
) -> AnyElement {
    let line = || {
        div()
            .flex()
            .items_center()
            .gap(metrics.space_xs())
            .flex_1()
            .min_w_0()
            .text_size(metrics.chat_message_preview_size())
            .line_height(metrics.chat_title_line_height())
            .overflow_hidden()
    };
    let text = |content: String| {
        parts::one_line()
            .text_left()
            .flex_1()
            .min_w_0()
            .child(crate::emoji::styled(content))
    };

    match preview {
        Preview::Empty => line()
            .text_color(parts::subtle(cx))
            .italic()
            .child(crate::tr!(NoMessages))
            .into_any_element(),

        // Typing is the one preview that is happening right now, so it takes
        // the accent colour the rest of the row spends on unread state.
        Preview::Typing(summary) => line()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(cx.theme().primary)
            .child(text(
                crate::i18n::Language::current().typing(summary, is_group, true),
            ))
            .into_any_element(),

        Preview::Draft(draft) => line()
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(cx.theme().primary)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(crate::tr!(Draft)),
            )
            .text_color(cx.theme().muted_foreground)
            .child(text(draft.clone()))
            .into_any_element(),

        Preview::Message {
            prefix,
            glyph,
            text: body,
            status,
        } => line()
            .text_color(cx.theme().muted_foreground)
            .children(status.map(|status| status_ticks(status, metrics.icon_small(), cx)))
            // Keep the separator outside the sender's bidi run. A Hebrew name
            // otherwise moves the colon to the avatar side of the preview.
            .children(prefix.as_ref().map(|prefix| {
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .max_w(gpui::relative(0.45))
                    .child(
                        parts::one_line()
                            .min_w_0()
                            .child(crate::emoji::styled(prefix.clone())),
                    )
                    .child(div().flex_shrink_0().child(":"))
            }))
            .children(glyph.map(|glyph| {
                Icon::new(icon_for(glyph))
                    .size(metrics.icon_small())
                    .flex_shrink_0()
                    .text_color(parts::subtle(cx))
            }))
            // Already one unstyled line with its markers taken out: the row
            // is built once per change and this runs per visible row per
            // frame, over text with no length limit.
            .child(text(body.clone()))
            .into_any_element(),
    }
}

fn render_unread(
    jid: &str,
    unread: &Unread,
    has_unread: bool,
    metrics: crate::theme::Metrics,
    cx: &App,
) -> Option<AnyElement> {
    if !has_unread {
        return None;
    }
    let badge_id = format!("unread-{jid}");
    let badge = div()
        .id(SharedString::from(badge_id.clone()))
        .debug_selector(move || badge_id.clone())
        .whitespace_nowrap()
        .flex_shrink_0()
        .rounded_full()
        .bg(cx.theme().primary)
        .flex()
        .items_center()
        .justify_center();

    Some(match unread {
        Unread::Count(count) => badge
            .min_w(metrics.unread_diameter())
            .h(metrics.unread_diameter())
            .line_height(metrics.chat_timestamp_size() + metrics.space_xxs())
            .px(if *count >= 10 {
                metrics.space_xs()
            } else {
                metrics.space_xxs()
            })
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_size(metrics.chat_timestamp_size())
            .text_color(cx.theme().primary_foreground)
            .child(
                div()
                    .id("unread-label")
                    .debug_selector(|| "unread-label".into())
                    .child(format_count(*count)),
            )
            .into_any_element(),
        // Marked unread by hand has no number. A pill containing a bullet
        // pretends to be a count of something; a dot does not.
        Unread::Marked => badge.size(metrics.space_md()).into_any_element(),
        Unread::None => return None,
    })
}

/// Cap the badge so a long-neglected group cannot widen the row.
fn format_count(count: u32) -> String {
    if count > 999 {
        "999+".to_string()
    } else {
        count.to_string()
    }
}

fn icon_for(glyph: PreviewGlyph) -> ProductIcon {
    match glyph {
        PreviewGlyph::Image => ProductIcon::Image,
        PreviewGlyph::Video => ProductIcon::Film,
        PreviewGlyph::Audio => ProductIcon::Mic,
        PreviewGlyph::Document => ProductIcon::FileText,
        PreviewGlyph::Sticker => ProductIcon::Sticker,
    }
}

#[cfg(test)]
mod tests {
    use super::format_count;

    #[test]
    fn a_neglected_group_cannot_widen_the_row() {
        assert_eq!(format_count(65), "65");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(4_312), "999+");
    }
}
