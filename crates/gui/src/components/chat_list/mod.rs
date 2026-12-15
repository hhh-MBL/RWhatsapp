//! The conversation sidebar: title, search, filters, list, account.

mod filters;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Entity, FocusHandle, IntoElement, ParentElement, Pixels, Size, Styled, div, prelude::*,
    size,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{Icon, IconName, VirtualListScrollHandle};
use gpui_component::{scroll::Scrollbar, v_virtual_list};

use crate::app::{
    ChatFilter, ChatListCache, Destination, SelectDown, SelectUp, ToggleSelectedCommunity,
    WhatsAppApp,
};
use crate::components::parts;
use crate::components::{EmptyState, ProductIcon, render_chat_item};
use crate::responsive::ResponsiveLayout;
use crate::theme::Metrics;

use filters::render_filters;

const CHAT_LIST_CONTEXT: &str = "ChatList";

/// Everything the sidebar draws, gathered by the caller so this stays a pure
/// function of one frame's state.
pub struct ChatListProps<'a> {
    pub cache: ChatListCache,
    pub destination: Destination,
    pub loading: bool,
    pub selected_jid: Option<String>,
    pub filter: ChatFilter,
    pub unread_count: usize,
    pub archived_count: usize,
    /// Whether a search is narrowing the list, which changes what an empty
    /// list means.
    pub is_searching: bool,
    pub search_input: Option<&'a Entity<InputState>>,
    pub account: Option<AccountSummary>,
    pub media: Option<Arc<dyn crate::session::MediaCache>>,
}

/// The linked-device row at the foot of the sidebar.
pub struct AccountSummary {
    pub name: String,
    pub status: String,
    pub is_healthy: bool,
}

/// One size per row, reused while the geometry and the count hold.
///
/// A thread local because this is the window's own thread and the value is a
/// per-frame convenience rather than state anybody owns; the key is
/// everything the sizes are derived from, so a base-font change or a resize
/// rebuilds them and nothing else does.
fn row_sizes(rows: usize, width: Pixels, height: Pixels) -> Rc<Vec<Size<Pixels>>> {
    /// The sizes and everything they were derived from.
    type Cached = (usize, Pixels, Pixels, Rc<Vec<Size<Pixels>>>);
    thread_local! {
        static SIZES: RefCell<Option<Cached>> = const { RefCell::new(None) };
    }
    SIZES.with(|held| {
        let mut held = held.borrow_mut();
        if let Some((count, w, h, sizes)) = held.as_ref()
            && *count == rows
            && *w == width
            && *h == height
        {
            return Rc::clone(sizes);
        }
        let sizes: Rc<Vec<Size<Pixels>>> = Rc::new(vec![size(width, height); rows]);
        *held = Some((rows, width, height, Rc::clone(&sizes)));
        sizes
    })
}

pub fn render_chat_list(
    props: ChatListProps<'_>,
    scroll_handle: &VirtualListScrollHandle,
    focus_handle: &FocusHandle,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let entity_for_up = entity.clone();
    let entity_for_down = entity.clone();
    let entity_for_toggle = entity.clone();

    let base = if layout.is_mobile() {
        div().w_full()
    } else {
        div().w(layout.sidebar_width())
    };

    base.id("chat-list-container")
        .pt(metrics.chat_list_top())
        .key_context(CHAT_LIST_CONTEXT)
        .track_focus(focus_handle)
        .on_action(move |_: &SelectUp, window, cx| {
            entity_for_up.update(cx, |app, cx| app.select_previous_chat(window, cx));
        })
        .on_action(move |_: &SelectDown, window, cx| {
            entity_for_down.update(cx, |app, cx| app.select_next_chat(window, cx));
        })
        .on_action(move |_: &ToggleSelectedCommunity, window, cx| {
            entity_for_toggle.update(cx, |app, cx| app.toggle_selected_community(window, cx));
        })
        .flex()
        .flex_col()
        .h_full()
        .bg(cx.theme().sidebar)
        // The boundary belongs to one side of it; the chat pane does not draw
        // its own.
        .when(!layout.is_mobile(), |el| {
            el.border_r_1().border_color(cx.theme().border)
        })
        .child(render_title_bar(
            props.destination,
            entity.clone(),
            metrics,
            cx,
        ))
        .children(
            props
                .search_input
                .cloned()
                .map(|input| render_search(input, metrics, cx)),
        )
        .when(props.destination == Destination::Chats, |el| {
            let show_archived_row =
                props.archived_count > 0 || props.filter == ChatFilter::Archived;
            let archive_entity = entity.clone();
            let in_archived = props.filter == ChatFilter::Archived;
            let archived_count = props.archived_count;
            let hover_bg = cx.theme().list_hover;
            el.child(render_filters(
                props.filter,
                props.unread_count,
                layout.sidebar_width() >= metrics.sidebar_width(),
                entity.clone(),
                metrics,
                cx,
            ))
            .when(show_archived_row && !props.is_searching, |el| {
                el.child(
                    div()
                        .id("archived-chats-banner")
                        .mx(metrics.space_md())
                        .mb(metrics.space_xs())
                        .px(metrics.space_lg())
                        .py(gpui::px(10.0))
                        .rounded(metrics.radius_lg())
                        .flex()
                        .items_center()
                        .gap(metrics.space_lg())
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, _window, cx| {
                            archive_entity.update(cx, |app, cx| {
                                app.set_chat_filter(
                                    if in_archived {
                                        ChatFilter::All
                                    } else {
                                        ChatFilter::Archived
                                    },
                                    cx,
                                );
                            });
                        })
                        .child(
                            Icon::new(if in_archived {
                                IconName::ArrowLeft
                            } else {
                                IconName::Inbox
                            })
                            .size(gpui::px(18.0))
                            .text_color(cx.theme().primary),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_size(metrics.text_secondary())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child(if in_archived {
                                    "Archived (Back to All)"
                                } else {
                                    "Archived"
                                }),
                        )
                        .when(!in_archived && archived_count > 0, |el| {
                            el.child(
                                div()
                                    .text_size(metrics.text_meta())
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().primary)
                                    .child(archived_count.to_string()),
                            )
                        }),
                )
            })
        })
        .child(render_rows(
            &props,
            scroll_handle,
            entity,
            layout,
            metrics,
            cx,
        ))
        .children(
            props
                .account
                .filter(|_| layout.is_mobile())
                .map(|account| render_account(account, metrics, cx)),
        )
}

fn render_title_bar(
    destination: Destination,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let settings_entity = entity.clone();

    div()
        .flex_shrink_0()
        .h(metrics.sidebar_header_height())
        .flex()
        .items_center()
        .justify_between()
        .pl(metrics.sidebar_gutter())
        .pr(metrics.sidebar_gutter())
        .child(
            div()
                .text_size(metrics.sidebar_title_size())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(destination.label()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_sm())
                .child(
                    Button::new("chats-menu")
                        .child(Icon::new(ProductIcon::More).size(metrics.toolbar_glyph()))
                        .ghost()
                        .size(metrics.avatar_header())
                        .rounded_full()
                        .tooltip(crate::tr!(More))
                        .dropdown_menu(move |menu, _, _| {
                            let settings_entity = settings_entity.clone();
                            let action = |kind: crate::app::Panel| {
                                let entity = settings_entity.clone();
                                PopupMenuItem::new(kind.title())
                                    .icon(Icon::from(match kind {
                                        crate::app::Panel::Group => ProductIcon::AddPerson,
                                        crate::app::Panel::Calls => ProductIcon::Calls,
                                        _ => ProductIcon::Image,
                                    }))
                                    .on_click(move |_, window, cx| {
                                        entity
                                            .update(cx, |app, cx| app.open_panel(kind, window, cx))
                                    })
                            };
                            let starred_entity = settings_entity.clone();
                            menu.item(action(crate::app::Panel::Group))
                                .item(
                                    PopupMenuItem::new("Starred messages")
                                        .icon(Icon::from(ProductIcon::WaCiStar))
                                        .on_click(move |_, _window, cx| {
                                            starred_entity
                                                .update(cx, |app, cx| app.open_starred_messages(cx));
                                        }),
                                )
                                .item(action(crate::app::Panel::Calls))
                                .item(action(crate::app::Panel::Media))
                                .item(
                                    PopupMenuItem::new(crate::tr!(Settings))
                                        .icon(Icon::from(ProductIcon::Settings))
                                        .on_click(move |_, window, cx| {
                                            settings_entity.update(cx, |app, cx| {
                                                app.open_settings(window, cx)
                                            });
                                        }),
                                )
                        }),
                )
                .child(
                    Button::new("new-chat")
                        .child(
                            Icon::new(ProductIcon::NewChat)
                                .size(metrics.toolbar_glyph())
                                .text_color(cx.theme().primary_foreground),
                        )
                        .custom(parts::green_action(cx))
                        .bg(cx.theme().primary)
                        .size(gpui::px(34.0))
                        .rounded_full()
                        .tooltip(crate::tr!(SearchOrStartANewChat))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            entity.update(cx, |app, cx| {
                                app.open_panel(crate::app::Panel::Contacts, window, cx)
                            });
                        }),
                ),
        )
}

fn render_search(
    input: Entity<InputState>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let is_rtl = crate::components::text_direction::is_rtl(&input.read(cx).value());
    div()
        .flex_shrink_0()
        .px(metrics.sidebar_gutter())
        .pb(metrics.space_md() + metrics.space_xxs())
        .child(
            div()
                .flex()
                .items_center()
                .h(metrics.search_field_height())
                .rounded_full()
                .bg(cx.theme().secondary)
                .px(metrics.space_lg())
                .child(
                    Input::new(&input)
                        .appearance(false)
                        .bordered(false)
                        .when(is_rtl, Styled::text_right)
                        .prefix(
                            Icon::new(ProductIcon::Search)
                                .size(metrics.space_xl() + metrics.space_xs())
                                .text_color(parts::subtle(cx)),
                        )
                        .cleanable(true),
                ),
        )
}

fn render_rows(
    props: &ChatListProps<'_>,
    scroll_handle: &VirtualListScrollHandle,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let rows = Arc::clone(&props.cache.rows);
    let selected = props.selected_jid.clone();
    let media = props.media.clone();
    let row_height = layout.chat_item_height() + metrics.chat_row_gap();

    // Row sizes are resolved geometry, so they have to be rebuilt whenever the
    // metrics behind them move — the cache keys on rem size and density for
    // exactly that reason. Kept between frames because they move rarely and
    // the vector is one entry per loaded conversation: rebuilt per frame, a
    // paged account allocated and filled thousands of identical entries to
    // draw a dozen rows, which is the opposite of what a virtual list is for.
    let item_sizes = row_sizes(rows.len(), layout.sidebar_width(), row_height);

    div().size_full().overflow_hidden().relative().map(|el| {
        if rows.is_empty() {
            el.child(render_empty(props, entity, metrics, cx))
        } else {
            let entity_for_rows = entity.clone();
            el.child(
                v_virtual_list(entity, "chat-list", item_sizes, {
                    move |view, visible_range, _scroll_handle, cx| {
                        // The reader is near the end of what has been loaded,
                        // so there had better be more behind it. Asked from
                        // here because this closure is the one place that
                        // knows which rows are on screen; asking twice for the
                        // same page is what the paging state prevents.
                        if crate::app::nearing_end(visible_range.end, rows.len()) {
                            view.want_more_chats(cx);
                        }
                        view.demand_avatars_for_visible_range(&rows, visible_range.clone(), cx);
                        visible_range
                            .map(|ix| {
                                let row = &rows[ix];
                                let is_selected = selected.as_deref() == Some(row.jid.as_str());
                                div()
                                    .pb(metrics.chat_row_gap())
                                    .pl(metrics.space_md() + metrics.space_xxs())
                                    .pr(metrics.sidebar_gutter())
                                    .child(render_chat_item(
                                        row,
                                        is_selected,
                                        entity_for_rows.clone(),
                                        layout,
                                        media.clone(),
                                        cx,
                                    ))
                            })
                            .collect()
                    }
                })
                .track_scroll(scroll_handle)
                .size_full(),
            )
            // The scrollbar belongs to the region that scrolls and sits at
            // its trailing edge, not inside the rows' padding — which is why
            // the rows carry their own `px` and the list itself runs to the
            // edge of the sidebar. Where the bar lands is the *handle's*
            // answer, not this overlay's: it paints over the bounds the scroll
            // handle reports, so the overlay only has to be there, and the
            // trailing edge comes from the list reaching one.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Scrollbar::vertical(scroll_handle)),
            )
        }
    })
}

/// An empty list means different things depending on why it is empty, and the
/// way out differs with it.
fn render_empty(
    props: &ChatListProps<'_>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    _cx: &App,
) -> impl IntoElement + use<> {
    let clear_entity = entity.clone();
    let reset_entity = entity;

    let empty = if props.loading {
        EmptyState::new(crate::tr!(Loading))
            .icon(IconName::Inbox)
            .description(crate::tr!(FetchingMoreConversations))
    } else if props.is_searching {
        EmptyState::new(crate::tr!(NoMatches))
            .icon(ProductIcon::Search)
            .description(crate::tr!(NoConversationOrMessageMatchesYourSearch))
            .action(crate::tr!(ClearSearch), move |window, cx| {
                clear_entity.update(cx, |app, cx| app.clear_search(window, cx));
            })
    } else if props.destination == Destination::Chats && props.filter != ChatFilter::All {
        EmptyState::new(match props.filter {
            ChatFilter::Unread => crate::tr!(NothingUnread),
            ChatFilter::Favorites => crate::tr!(NoChatFavorites),
            ChatFilter::Groups => crate::tr!(NoGroups),
            ChatFilter::Archived => crate::tr!(NoArchivedChats),
            ChatFilter::All => crate::tr!(NoChats),
        })
        .icon(IconName::Inbox)
        .description(crate::tr!(NothingHereUnderTheCurrentFilter))
        .action(crate::tr!(ShowAllChats), move |_window, cx| {
            reset_entity.update(cx, |app, cx| app.set_chat_filter(ChatFilter::All, cx));
        })
    } else {
        EmptyState::new(match props.destination {
            Destination::Channels => crate::tr!(NoChannelsYet),
            Destination::Communities => crate::tr!(NoCommunitiesYet),
            _ => crate::tr!(NoChatsYet),
        })
        .icon(IconName::Inbox)
        .description(crate::tr!(
            ConversationsAppearHereOnceYourPhoneFinishesSyncing
        ))
    };

    div()
        .size_full()
        .p(metrics.space_xl())
        .flex()
        .items_center()
        .justify_center()
        .child(empty.compact(true))
}

fn render_account(account: AccountSummary, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .h(metrics.sidebar_footer_height())
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .px(metrics.space_xl())
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            super::Avatar::new(account.name.clone(), &account.name, metrics.avatar_inline())
                .on(cx.theme().sidebar),
        )
        .child(
            parts::detail_stack()
                .child(
                    parts::one_line()
                        .text_size(metrics.text_secondary())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .child(crate::emoji::styled(account.name)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_sm())
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(metrics.text_micro())
                        .text_color(parts::subtle(cx))
                        .child(
                            div()
                                .size(metrics.space_sm())
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(if account.is_healthy {
                                    cx.theme().success
                                } else {
                                    cx.theme().warning
                                }),
                        )
                        .child(parts::one_line().min_w_0().child(account.status)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn the_space_toggle_binding_excludes_the_search_input_context() {
        let predicate = gpui::KeyBindingContextPredicate::parse("ChatList && !Input")
            .expect("valid list-only key context");
        let list = gpui::KeyContext::try_from("ChatList").expect("chat-list context");
        let input = gpui::KeyContext::try_from("Input").expect("input context");

        assert!(predicate.depth_of(std::slice::from_ref(&list)).is_some());
        assert!(predicate.depth_of(&[list, input]).is_none());
    }

    /// One entry per loaded conversation, rebuilt for every frame that draws
    /// a dozen rows. The sizes move when the geometry does and not otherwise.
    #[test]
    fn the_row_sizes_are_built_once_per_geometry() {
        let first = row_sizes(2000, px(320.0), px(64.0));
        let again = row_sizes(2000, px(320.0), px(64.0));
        assert!(
            Rc::ptr_eq(&first, &again),
            "the same list, the same frame's worth of geometry"
        );
        assert_eq!(first.len(), 2000);

        let wider = row_sizes(2000, px(400.0), px(64.0));
        assert!(!Rc::ptr_eq(&first, &wider), "a resize rebuilds them");
        let fewer = row_sizes(1999, px(400.0), px(64.0));
        assert!(!Rc::ptr_eq(&wider, &fewer), "and so does a row leaving");
    }
}
