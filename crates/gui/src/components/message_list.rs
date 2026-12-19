//! The timeline: dividers, bubbles, and the typing indicator.
//!
//! Every row measures itself. That is the whole design: `gpui::list` lays a
//! row out and asks how tall it turned out, so nothing anywhere has to
//! predict what a bubble will become. The list this replaced needed each
//! height up front, which meant a table of guesses in `app/messages.rs` and a
//! renderer here that had to agree with it — and when they disagreed, which
//! was often, bubbles overlapped or drifted apart.
//!
//! Anchored at the bottom, because a conversation is read from its end: that
//! is also what opens a chat on its newest message rather than its oldest.

use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, Hsla, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Window, div, list, prelude::FluentBuilder as _, px,
};
use gpui_component::scroll::Scrollbar;
use gpui_component::{ActiveTheme as _, Icon, IconName};

use crate::app::BubbleIds;
use crate::app::{MessageListCache, TimelineItem, WhatsAppApp};
use crate::components::message_bubble::render_encryption_notice;
use crate::components::message_bubble::{AudioProgress, BubbleProps};
use crate::components::parts;
use crate::components::{Avatar, BubbleText, EmptyState, ProductIcon, render_message_bubble};
use crate::responsive::ResponsiveLayout;
use crate::theme::{ActiveProductTheme as _, Metrics};
use crate::utils::format_date_divider;

use oxidezap_core::{ComposingKind, MediaType, TypingSummary};

/// A list state for a conversation, anchored at its newest row.
///
/// The overdraw is a screen either way — enough that a flick does not land on
/// blank space while the rows under it are measured, and bounded so a long
/// conversation is still only laying out what is near the reader. "A screen"
/// is a claim about the rows, so it comes off the rem scale like the row
/// heights do rather than sitting at a pixel count.
pub fn new_timeline_state(item_count: usize, metrics: Metrics) -> ListState {
    ListState::new(
        item_count,
        ListAlignment::Bottom,
        metrics.timeline_overdraw(),
    )
}

/// Smooth mouse-wheel scroll state for the chat timeline, mimicking Edge
/// WebView2 / Chromium's inertial glide while leaving precision trackpad pixel
/// deltas instantaneous.
#[derive(Default)]
struct SmoothScrollInner {
    remaining: f32,
    animating: bool,
    #[cfg(not(target_family = "wasm"))]
    last_frame: Option<std::time::Instant>,
    chat_jid: String,
}

#[derive(Clone, Default)]
pub struct SmoothScrollState(std::rc::Rc<std::cell::RefCell<SmoothScrollInner>>);

impl SmoothScrollState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&self) {
        let mut s = self.0.borrow_mut();
        s.remaining = 0.0;
        s.animating = false;
        #[cfg(not(target_family = "wasm"))]
        {
            s.last_frame = None;
        }
    }

    fn set_chat(&self, chat_jid: &str) {
        let mut s = self.0.borrow_mut();
        if s.chat_jid != chat_jid {
            s.chat_jid.clear();
            s.chat_jid.push_str(chat_jid);
            s.remaining = 0.0;
            s.animating = false;
            #[cfg(not(target_family = "wasm"))]
            {
                s.last_frame = None;
            }
        }
    }

    fn queue_delta(&self, delta_y: f32) -> bool {
        let mut s = self.0.borrow_mut();
        if s.remaining * delta_y < 0.0 {
            s.remaining = 0.0;
        }
        s.remaining = (s.remaining + delta_y).clamp(-2400.0, 2400.0);
        if s.animating {
            return false;
        }
        s.animating = true;
        #[cfg(not(target_family = "wasm"))]
        {
            s.last_frame = Some(std::time::Instant::now());
        }
        true
    }

    fn step(&self) -> Option<f32> {
        let mut s = self.0.borrow_mut();
        #[cfg(not(target_family = "wasm"))]
        let dt = {
            let now = std::time::Instant::now();
            let dt = s
                .last_frame
                .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
                .unwrap_or(1.0 / 60.0)
                .clamp(0.001, 0.05);
            s.last_frame = Some(now);
            dt
        };
        #[cfg(target_family = "wasm")]
        let dt = 1.0f32 / 60.0;
        if s.remaining.abs() < 0.4 {
            let last = s.remaining;
            s.remaining = 0.0;
            s.animating = false;
            #[cfg(not(target_family = "wasm"))]
            {
                s.last_frame = None;
            }
            return (last.abs() > 0.01).then_some(last);
        }
        // Critically damped exponential glide (~52ms time constant): ~90% in
        // 120ms and smoothly settled in ~240ms, matching WebView2 mouse wheel.
        let factor = 1.0 - (-dt / 0.052).exp();
        let delta = s.remaining * factor;
        s.remaining -= delta;
        Some(delta)
    }
}

fn schedule_smooth_scroll(
    smooth: SmoothScrollState,
    state: ListState,
    current_view: gpui::EntityId,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx| {
        let Some(delta) = smooth.step() else {
            return;
        };
        let moved = state.scroll_pixels(px(delta), current_view, window, cx);
        if !moved {
            smooth.reset();
            return;
        }
        if smooth.0.borrow().animating {
            schedule_smooth_scroll(smooth, state, current_view, window);
        }
    });
}

/// The conversation, as one frame draws it.
///
/// Three things share the pane and each takes its position from a different
/// place. The rows come from the cache, already woven with their dividers.
/// The gutter is theirs rather than the list's, because `gpui::list` ignores
/// the horizontal half of its own padding and a container that carries it
/// instead moves the list — and the scrollbar with it. And the bar goes over
/// the bounds `state` reports, so the overlay it sits in only has to cover
/// the pane.
#[allow(clippy::too_many_arguments)]
pub fn render_message_list(
    cache: MessageListCache,
    state: &ListState,
    smooth_scroll: SmoothScrollState,
    entity: Entity<WhatsAppApp>,
    typing_indicator: Entity<TypingIndicatorView>,
    chat_jid: SharedString,
    is_group: bool,
    is_own_number: bool,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    smooth_scroll.set_chat(&chat_jid);

    // What the list holds, not what the chat holds. In a conversation with no
    // history the other side may still be typing, and that row is the only
    // thing on screen with anything to say — drawn as an empty state instead,
    // the window said "No messages yet" over a live indicator, and the list
    // had already been synchronized to one row.
    if cache.items.is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .justify_center()
            .items_center()
            .p(metrics.space_xxxl())
            .child(
                EmptyState::new(crate::tr!(NoMessagesYet))
                    .icon(ProductIcon::MessageSquare)
                    .description(crate::tr!(SaySomethingToStartThisConversation)),
            )
            .into_any_element();
    }

    let messages = Arc::clone(&cache.messages);
    let ids = Arc::clone(&cache.ids);
    let text = Arc::clone(&cache.text);
    let items = Arc::clone(&cache.items);

    let gutter = layout.conversation_padding();
    let media_state = state.clone();
    let media_hits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let painted_media = std::rc::Rc::clone(&media_hits);
    let media_entity = entity.clone();
    let media_chat = chat_jid.clone();

    div()
        .flex_1()
        .min_h_0()
        .relative()
        .overflow_hidden()
        .child(render_wallpaper(cx))
        .on_children_prepainted(move |_, _, cx| {
            if !media_entity
                .read(cx)
                .media_cache()
                .is_some_and(|cache| cache.defers_message_media())
            {
                return;
            }
            let viewport = media_state.viewport_bounds();
            let mut visible: Vec<String> = std::mem::take(&mut *painted_media.borrow_mut())
                .into_iter()
                .filter(|(_, bounds): &(String, gpui::Bounds<gpui::Pixels>)| {
                    bounds.bottom() > viewport.top()
                        && bounds.top() < viewport.bottom()
                        && bounds.right() > viewport.left()
                        && bounds.left() < viewport.right()
                })
                .map(|(id, _)| id)
                .collect();
            visible.sort();
            visible.dedup();
            let entity = media_entity.clone();
            let jid = media_chat.to_string();
            cx.defer(move |cx| {
                entity.update(cx, |app, cx| app.note_visible_media(jid, visible, cx))
            });
        })
        .child(
            div()
                .absolute()
                .size_0()
                .child(crate::components::rich_text_selection::RetainedSelectionKeepalive),
        )
        .child(
            // The gutter is each row's, not the list's. `gpui::list` honours
            // the vertical half of its own padding and lays every row out at
            // the left edge of its bounds regardless of the horizontal half,
            // so asking the list for `px` left the bubbles flush against the
            // window — and putting it on a container around the list moved
            // the *list* inwards instead, which is a different thing again:
            // the list's bounds are what its scrollbar paints itself over, so
            // a gutter there hung the scrollbar a gutter's width inside the
            // pane, floating over the conversation rather than at its edge.
            list(state.clone(), move |ix, _window, cx| {
                let media_id = match items.get(ix) {
                    Some(TimelineItem::Message { ix, .. }) => messages
                        .get(*ix)
                        .filter(|message| entity.read(cx).has_deferred_media_reference(message))
                        .map(|message| message.id.clone()),
                    _ => None,
                };
                div()
                    .w_full()
                    .px(gutter)
                    .when_some(media_id, |element, id| {
                        let hits = std::rc::Rc::clone(&media_hits);
                        element.on_children_prepainted(move |bounds, _, _| {
                            if let Some(bounds) = bounds.first() {
                                hits.borrow_mut().push((id.clone(), *bounds));
                            }
                        })
                    })
                    .child(render_row(
                        &items,
                        &messages,
                        &ids,
                        &text,
                        ix,
                        &entity,
                        &typing_indicator,
                        &chat_jid,
                        is_group,
                        is_own_number,
                        layout,
                        metrics,
                        cx,
                    ))
                    .into_any_element()
            })
            .size_full()
            .py(layout.conversation_gap()),
        )
        // Intercept discrete mouse-wheel ticks in Capture phase (after `list`'s
        // hitbox so it covers the list, before overlays/menus so popups still
        // scroll natively) and glide them via `SmoothScrollState`.
        .child({
            let wheel_smooth = smooth_scroll.clone();
            let wheel_state = state.clone();
            gpui::canvas(
                |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
                move |_, hitbox, window, _| {
                    let wheel_smooth = wheel_smooth.clone();
                    let wheel_state = wheel_state.clone();
                    let current_view = window.current_view();
                    window.on_mouse_event(
                        move |event: &gpui::ScrollEvent, phase, window, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && hitbox.should_handle_scroll(window)
                                && matches!(event.delta, gpui::ScrollDelta::Lines(_))
                            {
                                // Windows default 3 lines/notch * 33.33px = 100px,
                                // matching Chromium/Edge WebView2 wheel step size.
                                let dy = f32::from(event.delta.pixel_delta(px(33.333)).y);
                                if dy.abs() < 0.01 {
                                    return;
                                }
                                cx.stop_propagation();
                                if wheel_smooth.queue_delta(dy) {
                                    schedule_smooth_scroll(
                                        wheel_smooth.clone(),
                                        wheel_state.clone(),
                                        current_view,
                                        window,
                                    );
                                }
                            }
                        },
                    );
                },
            )
            .absolute()
            .inset_0()
        })
        // A conversation scrolls as much as the sidebar does and said so with
        // nothing: how far back a reader is in a history that keeps growing
        // upwards as they page through it is exactly what a scrollbar is for.
        // The list's own state is the handle, because a self-measuring list is
        // the only thing that knows how tall its rows turned out — and it is
        // also what decides *where* the bar is drawn: a `Scrollbar` paints
        // itself over the bounds its handle reports, not over the element it
        // was hung from. So the overlay covers the pane rather than pinning an
        // edge of it, exactly as gpui-component hangs its own; the trailing
        // edge comes from the list reaching that edge, which is why the gutter
        // is on the rows.
        .child(div().absolute().inset_0().child(Scrollbar::vertical(state)))
        // Official WhatsApp Desktop floating scroll-to-bottom button when scrolled up.
        .when(state.is_scrolled_to_end() == Some(false), |el| {
            let jump_state = state.clone();
            let jump_smooth = smooth_scroll.clone();
            let fab_bg = cx.theme().secondary;
            let fab_hover = cx.theme().list_hover;
            let fab_border = cx.theme().border;
            let fab_fg = cx.theme().muted_foreground;
            el.child(
                div()
                    .id("scroll-to-bottom-fab")
                    .absolute()
                    .bottom(px(14.0))
                    .right(px(18.0))
                    .size(px(40.0))
                    .rounded_full()
                    .bg(fab_bg)
                    .hover(move |s| s.bg(fab_hover))
                    .border_1()
                    .border_color(fab_border)
                    .shadow_lg()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(px(20.0))
                            .text_color(fab_fg),
                    )
                    .on_click(move |_, _window, _cx| {
                        jump_smooth.reset();
                        jump_state.scroll_to_end();
                    }),
            )
        })
        .into_any_element()
}

/// One row, whatever kind it is.
///
/// Reads what it needs from the app *here*, once. The list has the app
/// checked out to call this, so a bubble that reached back for the same
/// entity would panic — everything they need travels in through props.
#[allow(clippy::too_many_arguments)]
fn render_row(
    items: &[TimelineItem],
    messages: &[Arc<oxidezap_core::ChatMessage>],
    ids: &[BubbleIds],
    text: &[BubbleText],
    ix: usize,
    entity: &Entity<WhatsAppApp>,
    typing_indicator: &Entity<TypingIndicatorView>,
    chat_jid: &SharedString,
    is_group: bool,
    is_own_number: bool,
    layout: ResponsiveLayout,
    metrics: Metrics,
    cx: &mut App,
) -> AnyElement {
    let Some(item) = items.get(ix) else {
        // The list asked for a row that is no longer there. Only reachable
        // for a frame after a splice, and an empty row is the honest answer.
        return div().into_any_element();
    };

    match item {
        TimelineItem::DateDivider(at) => render_date_divider(*at, metrics, cx).into_any_element(),
        TimelineItem::Typing(summary) => {
            render_typing(summary, is_group, typing_indicator.clone(), metrics, cx)
                .into_any_element()
        }
        TimelineItem::UnreadDivider(count) => {
            let label = if *count == 1 {
                "1 unread message".to_string()
            } else {
                format!("{count} unread messages")
            };
            div()
                .w_full()
                .my(metrics.space_sm())
                .py(metrics.space_xs())
                .bg(cx.theme().secondary.opacity(0.45))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px(metrics.space_lg())
                        .py(px(3.0))
                        .rounded_full()
                        .bg(cx.theme().popover)
                        .border_1()
                        .border_color(cx.theme().border.opacity(0.6))
                        .text_size(metrics.text_small())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .child(label),
                )
                .into_any_element()
        }
        TimelineItem::Encryption => div()
            .w_full()
            .flex()
            .justify_center()
            .py(metrics.space_md())
            .child(render_encryption_notice(metrics, cx))
            .into_any_element(),
        TimelineItem::Message { ix, starts_run } => {
            // `ids` is built from these same messages and indexed the same
            // way, so the two are asked for together: a row that cannot find
            // one cannot find the other either.
            let (Some(msg), Some(ids), Some(text)) =
                (messages.get(*ix), ids.get(*ix), text.get(*ix))
            else {
                return div().into_any_element();
            };
            let message_id = &msg.id;
            if crate::platform::channel_preview::AUTOMATIC
                && !entity.read(cx).awaiting_cached_media(chat_jid, msg)
                && msg.media.as_ref().is_some_and(|media| {
                    (media.data_is_preview || media.data.is_empty())
                        && super::super::app::preview_source(chat_jid, media).is_some()
                })
            {
                let entity = entity.clone();
                let chat = chat_jid.to_string();
                let id = message_id.clone();
                // Defer until the list releases its read of the app entity.
                cx.defer(move |cx| {
                    entity.update(cx, |app, cx| app.improve_channel_preview(chat, id, cx))
                });
            }

            let app = entity.read(cx);
            // Decoded once and reused: stickers additionally need the stable
            // Arc for animation state.
            //
            // A video's poster too, and it was the one that went without: the
            // fallback path clones the whole buffer — the `Arc` always has a
            // second holder, so it is never the cheap branch — and then hashes
            // every byte of it to name the image, on every repaint of every
            // visible bubble. Only while `data` really is the poster: once the
            // file arrives those bytes are the MP4, which has no still in it.
            let decoded_image = msg.media.as_ref().and_then(|m| {
                let cacheable = match m.media_type {
                    MediaType::Sticker | MediaType::Image => true,
                    MediaType::Video => m.data_is_preview,
                    _ => false,
                };
                (cacheable && !m.data.is_empty())
                    .then(|| app.get_decoded_image(message_id, m, cx))
                    .flatten()
            });
            // Progress belongs to the one clip that is loaded; a second voice
            // note in the same conversation must not borrow its position.
            let audio = (app.audio_owner() == Some(message_id.as_str())).then(|| AudioProgress {
                fraction: app.audio_progress(),
                elapsed_secs: app.audio_elapsed_secs(),
            });
            let props = BubbleProps {
                ids: ids.clone(),
                text: text.clone(),
                message: Arc::clone(msg),
                chat_jid: chat_jid.clone(),
                selection_order: *ix as u64,
                attempted_vote: app.attempted_poll_vote(chat_jid, message_id),
                playing_message_id: app.playing_message_id().map(|s| s.to_string()),
                is_group,
                is_own_number,
                quoted_sender_is_self: msg
                    .quoted
                    .as_ref()
                    .is_some_and(|quote| quote.sender == "Me" || app.is_own_number(&quote.sender)),
                starts_run: *starts_run,
                video_player_state: app.video_player_state(message_id),
                video_frame: app.video_current_frame(message_id),
                decoded_image,
                audio,
                playback_speed: app.playback_speed(),
                is_downloading: app.is_downloading(message_id)
                    || app.is_document_downloading(message_id),
                saved_document_path: app.saved_document_path(message_id),
                reaction_picker_open: app.reaction_picker_for() == Some(message_id.as_str()),
                selecting: app
                    .selection_in(chat_jid)
                    .filter(|_| WhatsAppApp::can_forward(msg))
                    .map(|selected| selected.contains(message_id)),
                is_preparing: app.is_audio_preparing(message_id),
                is_starred: app.is_message_starred(chat_jid, message_id),
                is_pinned: app
                    .pinned_message_for(chat_jid)
                    .is_some_and(|p| p.message_id == *message_id),
                is_highlighted: app.is_message_highlighted(chat_jid, message_id),
                poll_voter_avatars: msg
                    .poll
                    .as_ref()
                    .map(|poll| {
                        poll.ballots
                            .keys()
                            .take(12)
                            .map(|jid| {
                                let key = if jid == "self" {
                                    app.account_jid()
                                        .and_then(|me| app.avatar_cache_key_for(me))
                                } else {
                                    app.avatar_cache_key_for(jid)
                                };
                                (jid.clone(), key)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                sender_avatar_key: if is_group && !msg.is_from_me {
                    app.avatar_cache_key_for(&msg.sender)
                } else {
                    None
                },
                media_cache: if (is_group && !msg.is_from_me) || msg.poll.is_some() {
                    app.media_cache()
                } else {
                    None
                },
                experimental_view_once: app.experimental_view_once(),
                view_once_revealed: app.is_view_once_revealed(message_id),
                view_once_resend_requested: app.is_view_once_resend_requested(message_id),
            };

            render_message_bubble(props, entity.clone(), layout, cx).into_any_element()
        }
    }
}

/// A day's heading, pinned into the flow as its own row.
fn render_date_divider(
    at: chrono::DateTime<chrono::Utc>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let palette = &cx.product().palette;
    let pill_bg: gpui::Hsla = if palette.is_dark() {
        gpui::rgb(0x1d1f1f).into()
    } else {
        cx.theme().popover
    };

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .py(metrics.space_md())
        .child(
            div()
                .px(metrics.space_lg())
                .py(metrics.space_xs())
                .rounded(metrics.radius_sm())
                .bg(pill_bg)
                .border_1()
                .border_color(cx.theme().border.opacity(0.6))
                .text_size(metrics.text_small())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(cx.theme().muted_foreground)
                .child(format_date_divider(&at)),
        )
}

/// One texture shared across every conversation and reused while scrolling.
fn render_wallpaper(cx: &App) -> impl IntoElement + use<> {
    static DARK: std::sync::OnceLock<Arc<gpui::RenderImage>> = std::sync::OnceLock::new();
    static LIGHT: std::sync::OnceLock<Arc<gpui::RenderImage>> = std::sync::OnceLock::new();

    let dark = cx.product().palette.is_dark();
    let cache = if dark { &DARK } else { &LIGHT };
    let image = cache.get_or_init(|| {
        let mut pixels = image::load_from_memory(include_bytes!("../../assets/chat-doodles.png"))
            .expect("decode the embedded chat wallpaper")
            .into_rgba8();
        if dark {
            for pixel in pixels.pixels_mut() {
                pixel[3] = (pixel[3] as f32 * 1.38).round() as u8;
            }
        } else {
            for pixel in pixels.pixels_mut() {
                *pixel = image::Rgba([0, 0, 0, pixel[3] / 2]);
            }
        }
        Arc::new(gpui::RenderImage::new(smallvec::smallvec![
            image::Frame::new(pixels)
        ]))
    });
    let background = if dark {
        cx.theme().sidebar
    } else {
        cx.theme().background
    };

    div().absolute().inset_0().bg(background).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let size = image.size(0);
                let tile = gpui::size(
                    gpui::px(i32::from(size.width) as f32),
                    gpui::px(i32::from(size.height) as f32),
                );
                let mut y = bounds.top() + gpui::px(42.0) - tile.height;
                while y < bounds.bottom() {
                    let mut x = bounds.left() + gpui::px(1.0) - tile.width;
                    while x < bounds.right() {
                        let target = gpui::Bounds::new(gpui::point(x, y), tile);
                        if let Err(error) = window.paint_image(
                            bounds,
                            target,
                            gpui::Corners::default(),
                            image.clone(),
                            0,
                            false,
                        ) {
                            log::warn!("could not paint chat wallpaper: {error}");
                            return;
                        }
                        x += tile.width;
                    }
                    y += tile.height;
                }
            },
        )
        .size_full(),
    )
}

/// Exact cubic-bezier easing for WhatsApp Desktop's typing-dot Lottie keyframes
/// (`WAWebMessageBubbleTypingIndicator.react`: 60 fps, 100-frame loop, 72×72 box).
fn cubic_bezier_y(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    // Solve B_x(t) = x via Newton-Raphson with bisection fallback.
    let mut t = x;
    for _ in 0..6 {
        let mt = 1.0 - t;
        let bx = 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t;
        let dbx = 3.0 * mt * mt * x1 + 6.0 * mt * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        if dbx.abs() < 1e-5 {
            break;
        }
        t = (t - (bx - x) / dbx).clamp(0.0, 1.0);
    }
    let mt = 1.0 - t;
    3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t
}

/// Returns `(y_offset_px, diameter_px)` for dot `index` (`0..3`) at loop progress
/// `delta` (`0.0..=1.0`), matching the official WhatsApp 22×22px typing Lottie.
fn whatsapp_typing_dot_frame(index: usize, delta: f32) -> (f32, f32) {
    const SCALE: f32 = 22.0 / 72.0;
    const BASE_Y: f32 = 36.0;
    let frame = (delta.clamp(0.0, 1.0)) * 100.0;
    let t0 = 3.0 + (index as f32) * 5.0;

    let y = if frame < t0 || frame >= t0 + 69.0 {
        BASE_Y
    } else if frame < t0 + 11.0 {
        let u = cubic_bezier_y(0.358, 0.0, 0.667, 1.0, (frame - t0) / 11.0);
        36.0 + (28.0 - 36.0) * u
    } else if frame < t0 + 34.0 {
        let u = cubic_bezier_y(0.614, 0.0, 0.667, 1.0, (frame - (t0 + 11.0)) / 23.0);
        28.0 + (38.0 - 28.0) * u
    } else if frame < t0 + 51.0 {
        let u = cubic_bezier_y(0.364, 0.0, 0.369, 1.0, (frame - (t0 + 34.0)) / 17.0);
        38.0 + (32.0 - 38.0) * u
    } else {
        let u = cubic_bezier_y(0.344, 0.0, 0.384, 1.0, (frame - (t0 + 51.0)) / 18.0);
        32.0 + (36.0 - 32.0) * u
    };

    let size = if frame >= t0 + 30.0 && frame < t0 + 35.0 {
        let u = cubic_bezier_y(0.167, 0.149, 0.833, 0.851, (frame - (t0 + 30.0)) / 5.0);
        14.0 + 2.0 * u
    } else if frame >= t0 + 35.0 && frame < t0 + 59.0 {
        let u = cubic_bezier_y(0.167, 0.167, 0.833, 0.833, (frame - (t0 + 35.0)) / 24.0);
        16.0 - 2.0 * u
    } else {
        14.0
    };

    ((y - BASE_Y) * SCALE, size * SCALE)
}

/// Dedicated 60fps view for the WhatsApp 3-dot jumping typing animation (and
/// pulsing voice-recording mic). Living in its own `Entity` guarantees
/// `gpui-fast` repaints the dots every frame even inside `body.cached(...)`
/// and `gpui::list`, while consuming zero CPU whenever nobody is typing.
pub struct TypingIndicatorView {
    dot_colour: Hsla,
    mic_colour: Hsla,
    is_recording: bool,
}

impl TypingIndicatorView {
    pub fn new(cx: &App) -> Self {
        Self {
            dot_colour: cx.theme().muted_foreground,
            mic_colour: cx.theme().primary,
            is_recording: false,
        }
    }

    pub fn sync(&mut self, dot_colour: Hsla, mic_colour: Hsla, is_recording: bool) {
        self.dot_colour = dot_colour;
        self.mic_colour = mic_colour;
        self.is_recording = is_recording;
    }
}

impl Render for TypingIndicatorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            let _ = weak.update(cx, |_, cx| cx.notify());
        });

        let now_ms = wacore::time::now_millis().max(0) as u64;

        if self.is_recording {
            let delta = ((now_ms % 1200) as f32) / 1200.0;
            let wave = (delta * std::f32::consts::TAU).sin() * 0.5 + 0.5;
            return div()
                .flex()
                .items_center()
                .justify_center()
                .size(gpui::rems(0.875))
                .opacity(0.45 + 0.55 * wave)
                .child(
                    Icon::new(ProductIcon::Mic)
                        .size(gpui::rems(0.75))
                        .text_color(self.mic_colour),
                )
                .into_any_element();
        }

        let delta = ((now_ms % 1667) as f32) / 1667.0;
        let centers_x = [4.0f32, 13.0, 22.0];
        let dot_colour = self.dot_colour;

        div()
            .relative()
            .w(px(19.5))
            .h(px(16.5))
            .children((0..3).map(|ix| {
                let (dy, diameter) = whatsapp_typing_dot_frame(ix, delta);
                let half = diameter * 0.5;
                let left = centers_x[ix] - half;
                let top = 11.0 + dy - half;
                div()
                    .absolute()
                    .left(px(left * 0.75))
                    .top(px(top * 0.75))
                    .w(px(diameter * 0.75))
                    .h(px(diameter * 0.75))
                    .rounded_full()
                    .bg(dot_colour)
            }))
            .into_any_element()
    }
}

/// The three jumping dots (or pulsing mic when recording) at the foot of the timeline.
///
/// In a group it carries the avatars of whoever is typing, because "someone
/// is typing" in a busy group is not useful on its own.
fn render_typing(
    summary: &TypingSummary,
    is_group: bool,
    indicator: Entity<TypingIndicatorView>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let typists = summary.typists.clone();
    let overflow = summary.overflow();
    let label = crate::i18n::Language::current().typing(summary, is_group, false);
    let subtle = parts::subtle(cx);
    let bubble_bg = cx.product().hsla(cx.product().palette.message_received);
    let bubble_border = cx.theme().border.opacity(0.35);

    div()
        .w_full()
        .flex()
        .items_end()
        .gap(metrics.space_md())
        .py(metrics.space_xs())
        .when(is_group, |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .children(typists.iter().enumerate().map(|(ix, typist)| {
                        div()
                            // Overlapped on purpose: a stack reads as "these
                            // people", where a row reads as a list.
                            .when(ix > 0, |el| el.ml(-metrics.space_lg()))
                            .child(
                                Avatar::new(
                                    typist.jid.clone(),
                                    &typist.name,
                                    metrics.avatar_inline(),
                                )
                                .on(cx.theme().background),
                            )
                    }))
                    .when(overflow > 0, |el| {
                        el.child(
                            div()
                                .ml(-metrics.space_lg())
                                .size(metrics.avatar_inline())
                                .rounded_full()
                                .bg(cx.theme().secondary)
                                .border_2()
                                .border_color(cx.theme().background)
                                .flex()
                                .items_center()
                                .justify_center()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_size(metrics.text_micro())
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("+{overflow}")),
                        )
                    }),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_xs())
                .when(is_group, |el| {
                    el.child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(metrics.text_micro())
                            .text_color(subtle)
                            .child(label),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(metrics.space_sm())
                        .py(metrics.space_xs())
                        .rounded(metrics.radius_lg())
                        .rounded_tl(metrics.radius_bubble_tail())
                        .bg(bubble_bg)
                        .border_1()
                        .border_color(bubble_border)
                        .child(indicator),
                ),
        )
}

#[cfg(test)]
mod typing_tests {
    use super::whatsapp_typing_dot_frame;

    #[test]
    fn typing_dots_stagger_and_jump_per_whatsapp_lottie() {
        // At frame 14 (delta=0.14), dot 0 peaks at its highest jump (-2.44px),
        // while dot 2 has barely started moving (starts at frame 13).
        let (dy0, _) = whatsapp_typing_dot_frame(0, 0.14);
        let (dy2, _) = whatsapp_typing_dot_frame(2, 0.14);
        assert!(dy0 < -2.0, "dot 0 should jump upward at frame 14, got {dy0}");
        assert!(dy2 > dy0, "dot 2 should lag dot 0 by 10 frames, got {dy2}");

        // At frame 38 (delta=0.38), dot 0 is near its landing overshoot and size pulse.
        let (_, size_peak) = whatsapp_typing_dot_frame(0, 0.38);
        let (_, size_rest) = whatsapp_typing_dot_frame(0, 0.0);
        assert!(
            size_peak > size_rest,
            "dot should pulse slightly larger on landing ({size_peak} vs {size_rest})"
        );
    }

    #[gpui::test]
    fn smooth_scroll_next_frame_moves_list_without_panicking(cx: &mut gpui::TestAppContext) {
        use gpui::{
            IntoElement as _, ListAlignment, ListState, ParentElement as _, Render, Styled as _,
            canvas, div, list, px,
        };
        use super::{SmoothScrollState, schedule_smooth_scroll};

        struct ScrollView {
            state: ListState,
            smooth: SmoothScrollState,
            scheduled: bool,
        }
        impl Render for ScrollView {
            fn render(
                &mut self,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                let state = self.state.clone();
                let smooth = self.smooth.clone();
                let trigger = !self.scheduled;
                if trigger {
                    self.scheduled = true;
                }
                div()
                    .size_full()
                    .child(
                        list(state.clone(), |ix, _, _| {
                            div().h(px(40.0)).child(format!("row {ix}")).into_any_element()
                        })
                        .size_full(),
                    )
                    .child(canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            if trigger {
                                let view = window.current_view();
                                if smooth.queue_delta(100.0) {
                                    schedule_smooth_scroll(
                                        smooth.clone(),
                                        state.clone(),
                                        view,
                                        window,
                                    );
                                }
                            }
                        },
                    ))
                    .into_any_element()
            }
        }

        let handle = cx.open_window(gpui::size(px(300.0), px(200.0)), |_, _| ScrollView {
            state: ListState::new(30, ListAlignment::Bottom, px(100.0)),
            smooth: SmoothScrollState::new(),
            scheduled: false,
        });
        let view = cx.read(|cx| handle.entity(cx).unwrap());
        let mut window = gpui::VisualTestContext::from_window(handle.into(), cx);
        let state = window.read(|cx| view.read(cx).state.clone());

        window.draw(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(300.0), px(200.0)),
            |_, _| view.clone().into_any_element(),
        );
        // Drain the queued on_next_frame callback via simulate_next_frame (outside
        // any view render/paint pass, matching the exact production crash path).
        let ran = window.update(|window, cx| window.simulate_next_frame(cx));
        assert_eq!(ran, 1, "expected smooth scroll next-frame callback to run");
        let after = state.logical_scroll_top();
        assert!(
            after.item_ix < 25 || (after.item_ix == 25 && after.offset_in_item < px(0.0)),
            "expected smooth scroll to move upward from bottom viewport top (row 25): after={after:?}"
        );
    }
}
