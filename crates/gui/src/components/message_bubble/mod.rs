//! One message in the timeline.
//!
//! The time and its tick sit inline at the end of the last line rather than
//! on a row of their own, which is what lets a one-word message be a
//! one-word bubble. Nothing here predicts a height: the list measures each row
//! as it lays it out, so a padding changed in this file cannot drift out of
//! step with a number kept elsewhere.

pub mod audio;
pub(crate) mod business;
mod media;
mod poll;
mod quote;
mod reactions;
mod system;

use crate::retained_image::RetainedImage;
use std::sync::Arc;

use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::ContextMenuExt as _;
use gpui_component::{Icon, Sizable as _, h_flex, v_flex};

pub use audio::SPEEDS;
pub use system::render_encryption_notice;

use media::{MediaProps, render_media_content};
pub(crate) use media::{decode_sticker, sticker_payload_is_valid};
use poll::render_poll;
use quote::render_quote;
use reactions::{render_hover_actions, render_reaction_picker, render_reactions};

use crate::app::{
    BubbleIds, CopyMessage, DeleteSentMessage, EditMessage, ForwardMessage, OpenMessageLink,
    ReactToMessage, ReplyToMessage, RetryMessage, SelectMessage, WhatsAppApp, can_delete_sent,
};
use crate::components::parts;
use crate::components::{BubbleText, ProductIcon, bubble_status_ticks, render_rich_text};
use crate::responsive::ResponsiveLayout;
use crate::theme::{ActiveProductTheme as _, Metrics};
use crate::utils::format_time_local;
use crate::video::VideoPlayerState;
use rwhatsapp_core::ChatMessage;

/// Everything one bubble needs, gathered by the list.
pub struct BubbleProps {
    /// This row's element ids, formatted when the timeline was built.
    pub ids: BubbleIds,
    /// This row's text, parsed when the timeline was built. Travels with the
    /// row for the same reason the ids do: deriving it here is deriving it
    /// per frame for text that cannot change without a rebuild.
    pub text: BubbleText,
    /// Shared with the timeline's cache rather than copied out of it: a
    /// `ChatMessage` is four `String`s, a reaction map, a quote and a media
    /// handle, and the list builds one of these per visible row per frame.
    pub message: Arc<ChatMessage>,
    /// Which conversation this row is drawn in. A bubble does not carry it
    /// — the vote names the chat, so it travels in beside the message.
    pub chat_jid: SharedString,
    /// Current message index used when text spans multiple bubbles.
    pub selection_order: u64,
    /// Last vote requested here, not a confirmed vote.
    pub attempted_vote: Option<u32>,
    pub playing_message_id: Option<String>,
    pub is_group: bool,
    /// Whether the conversation is with your own number, which is what makes
    /// a sent message read the moment it lands.
    pub is_own_number: bool,
    /// Resolved while the list holds the app, so rendering never re-enters it.
    pub quoted_sender_is_self: bool,
    /// First message of a run by this author, which is what earns the sender
    /// name and the wider gap above.
    pub starts_run: bool,
    pub video_player_state: Option<VideoPlayerState>,
    pub video_frame: Option<Arc<RenderImage>>,
    pub decoded_image: Option<RetainedImage>,
    /// Where this clip's playback is, when this clip is the one playing.
    ///
    /// Read out by the list rather than looked up here: the virtual list has
    /// already leased the app to build this row, and reading that entity a
    /// second time inside the row panics. Every value a bubble needs from the
    /// app comes through this struct for that reason.
    pub audio: Option<AudioProgress>,
    pub playback_speed: f32,
    /// Whether this message's media is being fetched right now.
    pub is_downloading: bool,
    /// Exact native file produced by this message's download, if still known.
    pub saved_document_path: Option<std::path::PathBuf>,
    /// Whether the quick-react strip is open under this bubble. Travels
    /// with the row for the reason the ids do: reading the app here would
    /// re-enter the entity the virtual list already leased to build it.
    pub reaction_picker_open: bool,
    /// Whether its downloaded audio is being decoded or retimed for playback.
    pub is_preparing: bool,
    /// `None` outside selection; while selecting, whether this one is ticked.
    pub selecting: Option<bool>,
    /// Whether the user starred this message.
    pub is_starred: bool,
    /// Whether this message is currently pinned in the chat.
    pub is_pinned: bool,
    /// Temporary emerald highlight flash when jumped to from a quote/pin/search.
    pub is_highlighted: bool,
    /// Cached avatar keys for poll ballot voters (voter JID -> avatar cache key).
    pub poll_voter_avatars: std::collections::HashMap<String, Option<String>>,
    /// Cached avatar key for the message sender (used for group chat avatars & voice notes).
    pub sender_avatar_key: Option<String>,
    /// Shared media cache for rendering sender avatars.
    pub media_cache: Option<Arc<dyn crate::session::MediaCache>>,
    /// Whether Settings → Advanced enables experimental desktop view-once opening.
    pub experimental_view_once: bool,
    /// Whether this view-once media message was explicitly revealed in this session.
    pub view_once_revealed: bool,
    /// Whether an experimental PDO resend was already requested for this stub.
    pub view_once_resend_requested: bool,
}

/// How far into the voice note the player is.
#[derive(Debug, Clone, Copy)]
pub struct AudioProgress {
    /// 0..=1 through the clip.
    pub fraction: f32,
    pub elapsed_secs: f32,
}

pub fn render_message_bubble(
    props: BubbleProps,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let ids = props.ids;
    let message = props.message;
    // Call bubbles align left/right like official WhatsApp Desktop; other system notices stay centered.
    if let Some(notice) = &message.system {
        let time: SharedString = format_time_local(&message.timestamp).into();
        let row = div().w_full().flex().pt(metrics.bubble_gap_authored());
        let row = match notice {
            rwhatsapp_core::SystemNotice::Call(record) if record.is_outgoing => row.justify_end(),
            rwhatsapp_core::SystemNotice::Call(_) => row.justify_start(),
            _ => row.justify_center(),
        };
        let peer_jid = if matches!(notice, rwhatsapp_core::SystemNotice::Call(_)) {
            props.chat_jid.to_string()
        } else {
            message.sender.clone()
        };
        return row
            .child(system::render_system_row(
                notice,
                peer_jid,
                message.id.clone(),
                time,
                entity,
                metrics,
                cx,
            ))
            .into_any_element();
    }
    let is_from_me = message.is_from_me;
    let message_id = message.id.clone();
    let bubble_id = ids.bubble.clone();
    let content = &props.text;
    let time: SharedString = format_time_local(&message.timestamp).into();
    let menu_message = message.clone();
    let status = message.delivery_in(props.is_own_number).map(|s| {
        if props.is_group
            && matches!(
                s,
                rwhatsapp_core::MessageStatus::Read | rwhatsapp_core::MessageStatus::Played
            )
        {
            rwhatsapp_core::MessageStatus::Delivered
        } else {
            s
        }
    });
    let audio_status = if props.is_group
        && message.is_from_me
        && matches!(
            message.status,
            rwhatsapp_core::MessageStatus::Read | rwhatsapp_core::MessageStatus::Played
        )
    {
        rwhatsapp_core::MessageStatus::Delivered
    } else {
        message.status
    };
    let edited = message.edited && !message.revoked;
    let is_playing = props.playing_message_id.as_deref() == Some(message_id.as_str());
    let has_reactions = !message.reactions.is_empty();

    // A name if anyone has one, and the number if nobody does. The number is
    // drawn rather than stored: `sender_name` only ever gains a value, so a
    // row stamped with a number could never take the push name that arrives
    // after it, and everyone unknown would stay a number for the session.
    let sender_name: Option<SharedString> = (props.is_group && !is_from_me && props.starts_run)
        .then(|| SharedString::from(message.author_label().into_owned()));
    // The sender's own hue, so a group reads as a conversation between people
    // rather than a wall of one colour.
    let sender_hue = cx.product().speaker(&message.sender);

    let product = cx.product();
    let bubble_bg = if is_from_me {
        product.hsla(product.palette.message_sent)
    } else {
        product.hsla(product.palette.message_received)
    };

    let retry_entity = entity.clone();
    let has_choices = message
        .business
        .as_ref()
        .is_some_and(|card| !card.buttons.is_empty());
    let is_standalone_sticker = message
        .media
        .as_ref()
        .is_some_and(|m| m.media_type == rwhatsapp_core::MediaType::Sticker)
        && content.is_empty()
        && message.poll.is_none()
        && message.quoted.is_none();
    let is_standalone_video_note = message
        .media
        .as_ref()
        .is_some_and(|m| m.media_type == rwhatsapp_core::MediaType::Video && m.is_video_note)
        && content.is_empty()
        && message.poll.is_none()
        && message.quoted.is_none();
    let failed = message.is_failed();
    let is_sealed_view_once = message
        .media
        .as_ref()
        .is_some_and(|m| m.is_view_once && !props.view_once_revealed);
    let is_frameless = (is_standalone_sticker || is_standalone_video_note)
        && !failed
        && !is_sealed_view_once;
    let is_overlay_meta = message.media.as_ref().is_some_and(|m| {
        matches!(
            m.media_type,
            rwhatsapp_core::MediaType::Image
                | rwhatsapp_core::MediaType::Video
                | rwhatsapp_core::MediaType::Sticker
        )
    }) && !is_sealed_view_once
        && content.is_empty()
        && message.poll.is_none()
        && message.quoted.is_none();
    let photo_width = message
        .media
        .as_ref()
        .filter(|m| {
            !(m.is_view_once && !props.view_once_revealed)
                && matches!(
                    m.media_type,
                    rwhatsapp_core::MediaType::Image | rwhatsapp_core::MediaType::Video
                )
        })
        .map(|m| {
            if m.is_video_note {
                let d = f32::from(metrics.video_note_size()).min(layout.max_media_size());
                if is_standalone_video_note {
                    gpui::px(d).min(layout.max_bubble_width())
                } else {
                    (gpui::px(d) + metrics.space_sm()).min(layout.max_bubble_width())
                }
            } else {
                let (w, _) = crate::utils::scale_media_dimensions(
                    m.width.unwrap_or(300),
                    m.height.unwrap_or(300),
                    layout.max_media_size(),
                );
                (gpui::px(w) + metrics.space_sm()).min(layout.max_bubble_width())
            }
        });
    let card_width = if has_choices {
        Some(metrics.business_card_width())
    } else if message.poll.is_some() {
        Some(gpui::px(336.0).min(layout.max_bubble_width()))
    } else if photo_width.is_some() {
        photo_width
    } else if message.quoted.is_some() {
        Some(metrics.quote_width())
    } else {
        None
    };
    let limit = card_width
        .unwrap_or(layout.max_bubble_width())
        .min(layout.max_bubble_width());
    let retry_id = message_id.clone();
    // Whether there is anything to send again — which is not the same
    // question as whether the send failed, and drawing the button off the
    // latter offered a retry that had nothing to put on the wire.
    let can_retry = message.resend().is_some();

    // Right-click anywhere on the row, which is what a desktop reader reaches
    // for and the only route to these commands that does not require finding a
    // control that is invisible until the pointer is already over it.
    let menu_id = message_id.clone();
    let menu_text = message
        .business
        .as_ref()
        .map_or_else(|| message.content.clone(), |business| business.summary());
    let menu_failed = can_retry;
    let menu_jid = props.chat_jid.clone();
    let now_ms = wacore::time::now_millis();
    let menu_delete_for_me = can_delete_sent(&message, false, now_ms);
    let menu_delete_for_everyone = can_delete_sent(&message, true, now_ms);
    // A refcount, not a rescan: the row's text already parsed these when the
    // timeline was built, and the targets were shared then.
    let menu_links = content.link_targets().clone();

    div()
        .id(ids.row.clone())
        .w_full()
        // The row gives before the gutter does: a bubble at its maximum width
        // plus the action bar beside it is wider than a narrow pane, and
        // without this the overflow went out through the window's edge.
        .min_w_0()
        .when(props.is_highlighted, |el| {
            el.bg(cx.theme().primary.opacity(0.16))
                .rounded(metrics.radius_md())
        })
        .flex()
        .group(ids.group.clone())
        .map(|el| {
            if is_from_me {
                el.justify_end()
            } else {
                el.justify_start()
            }
        })
        .pt(if props.starts_run {
            metrics.bubble_gap_authored()
        } else {
            metrics.bubble_gap_grouped()
        })
        .items_end()
        .gap(metrics.space_md())
        // While selecting, every row carries a tick box at the left edge and a
        // click anywhere on the row toggles it. `mr_auto` keeps the box left
        // of a right-aligned bubble.
        .when_some(props.selecting, |el, ticked| {
            let toggle = entity.clone();
            let toggle_id = message_id.clone();
            let toggle_box = toggle.clone();
            let toggle_box_id = toggle_id.clone();
            use gpui_component::switch::Switch;
            el.cursor_pointer()
                .on_click(move |_, _, cx| {
                    toggle.update(cx, |app, cx| app.toggle_selected(&toggle_id, cx));
                })
                .child(
                    Switch::new(ids.select.clone())
                        .accessibility_label(crate::tr!(SelectMessages))
                        .checked(ticked)
                        .on_click(move |_: &bool, _, cx| {
                            cx.stop_propagation();
                            toggle_box
                                .update(cx, |app, cx| app.toggle_selected(&toggle_box_id, cx));
                        }),
                )
        })
        // Official WhatsApp Desktop group chat: show 28x28 circular sender avatar
        // next to every incoming group message run (never for own messages).
        .when(props.is_group && !is_from_me, |el| {
            if props.starts_run {
                let avatar_name = message
                    .sender_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&message.sender);
                let avatar_entity = entity.clone();
                let avatar_jid = message.sender.clone();
                el.child(
                    div()
                        .id(SharedString::from(format!("sender-avatar-{message_id}")))
                        .flex_shrink_0()
                        .self_start()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            avatar_entity
                                .update(cx, |app, cx| app.open_chat_info(avatar_jid.clone(), cx));
                        })
                        .child(
                            crate::components::Avatar::new(
                                message.sender.clone(),
                                avatar_name,
                                gpui::px(28.0),
                            )
                            .picture(props.sender_avatar_key.clone(), props.media_cache.clone())
                            .on(cx.theme().background),
                        ),
                )
            } else {
                el.child(div().w(gpui::px(28.0)).flex_shrink_0())
            }
        })
        // The action bar sits outside the bubble on the side the reader's eye
        // is not already on, so it never covers the message it acts upon.
        .when(is_from_me, |el| {
            el.child(
                div()
                    .flex_shrink_0()
                    .when(!layout.is_mobile(), |el| {
                        if is_from_me {
                            el.ml(-layout.conversation_padding() + metrics.space_md())
                        } else {
                            el.mr(-layout.conversation_padding() + metrics.space_md())
                        }
                    })
                    .invisible()
                    .group_hover(ids.group.clone(), |s| s.visible())
                    .child(render_hover_actions(
                        &ids,
                        message_id.clone(),
                        message.content.clone(),
                        WhatsAppApp::can_forward(&message),
                        entity.clone(),
                        metrics,
                        cx,
                    )),
            )
        })
        .child(
            v_flex()
                .min_w_0()
                .max_w(limit)
                .when(card_width.is_some(), |el| el.w(limit))
                .when(is_from_me, |el| el.items_end())
                .when(!is_from_me, |el| el.items_start())
                .relative()
                .when(props.starts_run && !is_frameless, |el| {
                    let width = metrics.bubble_tail_width();
                    let tail = gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let mut path = gpui::PathBuilder::fill();
                            path.move_to(bounds.origin);
                            path.line_to(bounds.top_right());
                            path.line_to(if is_from_me {
                                bounds.bottom_left()
                            } else {
                                bounds.bottom_right()
                            });
                            path.close();
                            if let Ok(path) = path.build() {
                                window.paint_path(path, bubble_bg);
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .w(width)
                    .h(metrics.bubble_tail_height());
                    el.child(if is_from_me {
                        tail.right(-width)
                    } else {
                        tail.left(-width)
                    })
                })
                .child(
                    div()
                        .id(bubble_id)
                        .max_w(limit)
                        .when(card_width.is_some(), |el| el.w_full())
                        // The guarantee, not the fix: whatever a child does
                        // with an unbreakable token, a URL, or a caption, it
                        // is painted inside the bubble or not at all.
                        .overflow_hidden()
                        .when(!is_frameless, |el| {
                            el.px(metrics.bubble_padding_x())
                                .py(metrics.space_sm())
                                .when(photo_width.is_some(), |el| el.p(metrics.space_sm() * 0.5))
                                .when(message.quoted.is_some() && photo_width.is_none(), |el| {
                                    el.p(metrics.space_xs())
                                })
                                // WhatsApp bubble silhouette: first bubble in a run has a sharp
                                // top-trailing (outgoing) or top-leading (incoming) tail corner.
                                .rounded(metrics.radius_sm())
                                .when(props.starts_run, |el| {
                                    if is_from_me {
                                        el.rounded_tr(metrics.radius_bubble_tail())
                                    } else {
                                        el.rounded_tl(metrics.radius_bubble_tail())
                                    }
                                })
                                .bg(bubble_bg)
                        })
                        .when(is_frameless, |el| el.p_0())
                        .when(failed, |el| el.border_1().border_color(cx.theme().danger))
                        .child(
                            v_flex()
                                .gap(metrics.space_xs())
                                .children(sender_name.map(|name| {
                                    let name_entity = entity.clone();
                                    let name_jid = message.sender.clone();
                                    let phone_hint = message
                                        .sender
                                        .strip_suffix("@s.whatsapp.net")
                                        .filter(|num| {
                                            !num.is_empty()
                                                && num.chars().all(|c| c.is_ascii_digit())
                                                && !name.contains(num)
                                        })
                                        .map(|num| format!("+{num}"));
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .items_center()
                                        .justify_between()
                                        .gap(metrics.space_sm())
                                        .when(is_frameless, |el| {
                                            el.self_start()
                                                .w_auto()
                                                .px(metrics.space_sm())
                                                .py(gpui::px(2.0))
                                                .rounded(metrics.radius_sm())
                                                .bg(bubble_bg)
                                        })
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "sender-name-{message_id}"
                                                )))
                                                .min_w_0()
                                                .truncate()
                                                .text_size(metrics.text_small())
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(sender_hue)
                                                .cursor_pointer()
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    name_entity.update(cx, |app, cx| {
                                                        app.open_chat_info(name_jid.clone(), cx)
                                                    });
                                                })
                                                .child(crate::emoji::styled(name)),
                                        )
                                        .when_some(
                                            phone_hint.filter(|_| !is_frameless),
                                            |el, phone| {
                                                el.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(metrics.text_micro())
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(phone),
                                                )
                                            },
                                        )
                                }))
                                .children(message.quoted.as_ref().map(|quoted| {
                                    render_quote(
                                        quoted,
                                        props.quoted_sender_is_self,
                                        entity.clone(),
                                        metrics,
                                        cx,
                                    )
                                }))
                                .children(message.business.as_ref().map(|_| {
                                    business::render_header(
                                        content.business(),
                                        props.selection_order,
                                        metrics,
                                        cx,
                                    )
                                }))
                                .children(message.poll.as_ref().map(|poll| {
                                    render_poll(
                                        poll,
                                        props.chat_jid.clone(),
                                        &message_id,
                                        props.attempted_vote,
                                        bubble_bg,
                                        &props.poll_voter_avatars,
                                        props.media_cache.clone(),
                                        entity.clone(),
                                        metrics,
                                        cx,
                                    )
                                }))
                                .children(
                                    message
                                        .card
                                        .as_ref()
                                        .filter(|_| {
                                            message.media.is_none() && message.poll.is_none()
                                        })
                                        .map(|card| {
                                            render_special_card(
                                                card,
                                                props.chat_jid.clone(),
                                                message_id.clone(),
                                                props.experimental_view_once,
                                                props.view_once_resend_requested,
                                                entity.clone(),
                                                metrics,
                                                cx,
                                            )
                                        }),
                                )
                                .children(
                                    message
                                        .link_preview
                                        .as_ref()
                                        .filter(|_| message.media.is_none())
                                        .map(|lp| {
                                            render_link_preview(lp, &message_id, metrics, cx)
                                        }),
                                )
                                .when_some(message.media.clone(), |el, media_content| {
                                    render_media_content(
                                        el,
                                        media_content,
                                        message_id.clone(),
                                        is_playing,
                                        entity.clone(),
                                        MediaProps {
                                            chat_jid: props.chat_jid.clone(),
                                            video_player_state: props.video_player_state,
                                            video_frame: props.video_frame.clone(),
                                            decoded_image: props.decoded_image.clone(),
                                            audio: props.audio,
                                            playback_speed: props.playback_speed,
                                            listened: audio::played_label(
                                                message.is_from_me,
                                                audio_status,
                                            ),
                                            is_downloading: props.is_downloading,
                                            is_preparing: props.is_preparing,
                                            saved_document_path: props.saved_document_path.clone(),
                                            max_media_size: layout.max_media_size(),
                                            sticker_size: layout.sticker_size(),
                                            experimental_view_once: props.experimental_view_once,
                                            view_once_revealed: props.view_once_revealed,
                                        },
                                        cx,
                                    )
                                })
                                // Captionless photo/video/sticker: overlay timestamp on the
                                // bottom-right corner (1:1 with Official WhatsApp Desktop).
                                .when(is_overlay_meta, |el| {
                                    let overlay_bottom = if is_frameless {
                                        gpui::px(4.0)
                                    } else {
                                        gpui::px(8.0)
                                    };
                                    let overlay_right = if is_frameless {
                                        gpui::px(4.0)
                                    } else {
                                        gpui::px(10.0)
                                    };
                                    el.relative().child(
                                        div()
                                            .absolute()
                                            .bottom(overlay_bottom)
                                            .right(overlay_right)
                                            .px(gpui::px(6.0))
                                            .py(gpui::px(2.0))
                                            .rounded(gpui::px(6.0))
                                            .bg(parts::scrim(cx).opacity(if is_frameless {
                                                0.60
                                            } else {
                                                0.48
                                            }))
                                            .child(render_meta(
                                                time.clone(),
                                                status,
                                                true,
                                                true,
                                                edited,
                                                props.is_starred,
                                                props.is_pinned,
                                                ids.edited.clone(),
                                                metrics,
                                                cx,
                                            )),
                                    )
                                })
                                // Text and its trailing meta share one line
                                // box, so a short message is a short bubble.
                                .when(!is_overlay_meta, |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .when(message.quoted.is_some(), |el| {
                                                    el.px(metrics.space_xs())
                                                        .pb(metrics.space_xxs())
                                                })
                                                .items_end()
                                                .gap(metrics.space_xs())
                                                .when(
                                                    message.poll.is_none()
                                                        && message.card.is_none()
                                                        && !content.is_empty(),
                                                    |el| {
                                                        el.child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_size(
                                                                    metrics.message_text_size(),
                                                                )
                                                                .line_height(
                                                                    metrics
                                                                        .chat_title_line_height(),
                                                                )
                                                                .text_color(cx.theme().foreground)
                                                                .child(render_rich_text(
                                                                    content,
                                                                    ids.selection_key.clone(),
                                                                    props
                                                                        .selection_order
                                                                        .saturating_mul(3)
                                                                        .saturating_add(1),
                                                                    cx,
                                                                )),
                                                        )
                                                    },
                                                )
                                                .child(
                                                    div().ml_auto().flex_shrink_0().child(
                                                        render_meta(
                                                            time,
                                                            status,
                                                            is_from_me,
                                                            false,
                                                            edited,
                                                            props.is_starred,
                                                            props.is_pinned,
                                                            ids.edited.clone(),
                                                            metrics,
                                                            cx,
                                                        ),
                                                    ),
                                                ),
                                        )
                                    },
                                )
                                .when(message.poll.is_some(), |el| {
                                    el.child(poll::render_poll_footer(
                                        props.chat_jid.clone(),
                                        &message_id,
                                        entity.clone(),
                                        metrics,
                                        cx,
                                    ))
                                })
                                .children(message.business.as_ref().map(|business| {
                                    business::render_footer(
                                        business,
                                        content.business(),
                                        props.selection_order,
                                        metrics,
                                        cx,
                                    )
                                })),
                        ),
                )
                .when_some(
                    message
                        .business
                        .as_ref()
                        .filter(|card| !card.buttons.is_empty()),
                    |el, card| {
                        el.child(business::render_choices(
                            entity.clone(),props.chat_jid.clone().into(),message.id.clone(),
                            card,
                            content.business(),
                            metrics,
                            cx,
                        ))
                    },
                )
                .when(can_retry, |el| {
                    // Sending again is a command, not a surface: a styled div
                    // has no keyboard activation, so a failed message would
                    // only be recoverable with a pointer.
                    let danger = cx.theme().danger;
                    el.child(
                        div().mt(metrics.space_xs()).child(
                            Button::new(ids.retry.clone())
                                .label(crate::tr!(NotSentRetry))
                                .ghost()
                                .xsmall()
                                .rounded_full()
                                .bg(danger.opacity(0.16))
                                .text_color(danger)
                                .hover(move |s| s.bg(danger.opacity(0.26)))
                                .tooltip(crate::tr!(SendThisMessageAgain))
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    retry_entity.update(cx, |app, cx| {
                                        app.retry_send(&retry_id, window, cx)
                                    });
                                }),
                        ),
                    )
                })
                .when(props.reaction_picker_open, |el| {
                    el.child(render_reaction_picker(
                        &message_id,
                        entity.clone(),
                        metrics,
                        cx,
                    ))
                })
                .when(has_reactions, |el| {
                    el.child(render_reactions(
                        message.reactions.clone(),
                        props.chat_jid.to_string(),
                        message_id.clone(),
                        entity.clone(),
                        is_from_me,
                        metrics,
                        cx,
                    ))
                }),
        )
        .when(!is_from_me, |el| {
            el.child(
                div()
                    .flex_shrink_0()
                    .when(!layout.is_mobile(), |el| {
                        if is_from_me {
                            el.ml(-layout.conversation_padding() + metrics.space_md())
                        } else {
                            el.mr(-layout.conversation_padding() + metrics.space_md())
                        }
                    })
                    .invisible()
                    .group_hover(ids.group.clone(), |s| s.visible())
                    .child(render_hover_actions(
                        &ids,
                        message_id.clone(),
                        message.content.clone(),
                        WhatsAppApp::can_forward(&message),
                        entity.clone(),
                        metrics,
                        cx,
                    )),
            )
        })
        // Last in the chain: the wrapper is no longer a `Div`, so anything
        // styled after this would have nowhere to go.
        .context_menu({
            let ctx_entity = entity.clone();
            let ctx_jid = props.chat_jid.to_string();
            let ctx_msg_id = message_id.clone();
            let ctx_starred = props.is_starred;
            move |menu, _window, _cx| {
            let mut menu = menu.min_w(gpui::px(160.0)).max_w(gpui::px(245.0))
                .menu_with_icon(crate::tr!(Reply), ProductIcon::Reply, Box::new(ReplyToMessage {
                    id: menu_id.clone().into(),
                }));
            if crate::app::editing::can_edit_text(&menu_message, wacore::time::now_millis()) {
                menu = menu.menu_with_icon(
                    crate::tr!(Edit),
                    ProductIcon::WaCiEdit,
                    Box::new(EditMessage {
                        id: menu_id.clone().into(),
                    }),
                );
            }
            // Forward is the one message; Select ticks every message so several
            // can go at once.
            let menu = if WhatsAppApp::can_forward(&menu_message) {
                menu.menu_with_icon(
                    crate::tr!(Forward),
                    ProductIcon::Forward,
                    Box::new(ForwardMessage {
                        id: menu_id.clone().into(),
                    }),
                )
                .menu_with_icon(
                    crate::tr!(SelectMessages),
                    ProductIcon::CheckCheck,
                    Box::new(SelectMessage {
                        id: menu_id.clone().into(),
                    }),
                )
            } else {
                menu
            };
            #[cfg(windows)]
            let menu = if menu_message.media.as_ref().is_some_and(|m| matches!(m.media_type, rwhatsapp_core::MediaType::Audio)) {
                let entity = ctx_entity.clone();
                let jid = ctx_jid.clone();
                let id = ctx_msg_id.clone();
                menu.item(gpui_component::menu::PopupMenuItem::new(crate::app::extras::transcript_label())
                    .icon(Icon::new(ProductIcon::Mic))
                    .on_click(move |_, _, cx| entity.update(cx, |app, cx| app.transcribe_voice(&jid, &id, cx))))
            } else { menu };
            let menu = if menu_text.is_empty() {
                menu
            } else {
                menu.menu_with_icon(
                    crate::tr!(CopyText),
                    ProductIcon::Copy,
                    Box::new(CopyMessage {
                        text: menu_text.clone().into(),
                    }),
                )
            };
            // One command per address, naming what it opens: the inline
            // ranges answer only the pointer, and a menu item is activatable
            // once the menu is open, which those ranges never are.
            let mut menu = menu;
            {
                let star_entity = ctx_entity.clone();
                let pin_entity = ctx_entity.clone();
                let pin_jid = ctx_jid.clone();
                let pin_id = ctx_msg_id.clone();
                let star_jid = ctx_jid.clone();
                let star_id = ctx_msg_id.clone();
                let info_entity = ctx_entity.clone();
                let info_jid = ctx_jid.clone();
                let info_id = ctx_msg_id.clone();
                menu = menu
                    .item(
                        gpui_component::menu::PopupMenuItem::new("Pin / Unpin message")
                            .icon(Icon::new(ProductIcon::Pin))
                            .on_click(move |_, _window, cx| {
                                pin_entity.update(cx, |app, cx| {
                                    app.toggle_pin_message(pin_jid.clone(), pin_id.clone(), cx);
                                });
                            }),
                    )
                    .item(
                        gpui_component::menu::PopupMenuItem::new(if ctx_starred {
                            "Unstar message"
                        } else {
                            "Star message"
                        })
                        .icon(Icon::new(ProductIcon::WaCiStar))
                        .on_click(move |_, _window, cx| {
                            star_entity.update(cx, |app, cx| {
                                app.toggle_star_message(star_jid.clone(), star_id.clone(), cx);
                            });
                        }),
                    )
                    .item(
                        gpui_component::menu::PopupMenuItem::new("Message info").icon(Icon::new(ProductIcon::FileText)).on_click(
                            move |_, _window, cx| {
                                info_entity.update(cx, |app, cx| {
                                    app.open_message_info(info_jid.clone(), info_id.clone(), cx);
                                });
                            },
                        ),
                    );
            }
            #[cfg(windows)]
            let mut menu = menu.menu_with_icon(
                if crate::i18n::Language::current().code() == "he" { "כלים נוספים" } else { "More tools" },
                ProductIcon::More,
                Box::new(crate::app::ChatTools { jid: menu_jid.clone(), id: menu_id.clone().into() }),
            );
            for target in menu_links.iter() {
                menu = menu.menu(
                    crate::tr!(open_target, target),
                    Box::new(OpenMessageLink {
                        url: target.clone(),
                    }),
                );
            }
            if menu_delete_for_everyone {
                menu = menu.separator().menu_with_icon(
                    crate::tr!(DeleteForEveryone),
                    ProductIcon::Trash,
                    Box::new(DeleteSentMessage {
                        jid: menu_jid.clone(),
                        id: menu_id.clone().into(),
                        for_everyone: true,
                    }),
                );
            }
            if menu_delete_for_me {
                menu = menu.menu_with_icon(
                    crate::tr!(DeleteForMe),
                    ProductIcon::Trash,
                    Box::new(DeleteSentMessage {
                        jid: menu_jid.clone(),
                        id: menu_id.clone().into(),
                        for_everyone: false,
                    }),
                );
            }
            if menu_failed {
                menu.separator().menu(
                    crate::tr!(SendAgain),
                    Box::new(RetryMessage {
                        id: menu_id.clone().into(),
                    }),
                )
            } else {
                menu
            }
        }})
        .into_any_element()
}

/// The time and, on our own messages, its tick.
#[allow(clippy::too_many_arguments)]
fn render_meta(
    time: SharedString,
    status: Option<rwhatsapp_core::MessageStatus>,
    is_from_me: bool,
    on_scrim: bool,
    edited: bool,
    is_starred: bool,
    is_pinned: bool,
    edited_id: SharedString,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    // On a dark media scrim, always use light scrim ink regardless of preset.
    // On the sent bubble the muted ink is unreadable against the brand
    // colour, so the meta lifts out of the bubble's own hue instead.
    let colour = if on_scrim {
        parts::on_scrim(cx).opacity(0.92)
    } else if is_from_me {
        if product.palette.is_dark() {
            gpui::hsla(0.0, 0.0, 1.0, 0.62)
        } else {
            product.hsla(product.palette.subtle_foreground)
        }
    } else if product.palette.is_dark() {
        gpui::hsla(0.0, 0.0, 1.0, 0.56)
    } else {
        parts::subtle(cx)
    };

    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(metrics.space_xs())
        .children(is_pinned.then(|| {
            Icon::new(ProductIcon::Pin)
                .size(metrics.chat_timestamp_size())
                .text_color(colour)
        }))
        .children(is_starred.then(|| {
            div()
                .text_size(metrics.chat_timestamp_size())
                .line_height(metrics.chat_timestamp_line_height())
                .text_color(colour)
                .child("★")
        }))
        .children(edited.then(|| {
            let selector = edited_id.clone();
            div()
                .id(edited_id)
                .debug_selector(move || selector.to_string())
                .text_size(metrics.chat_timestamp_size())
                .line_height(metrics.chat_timestamp_line_height())
                .text_color(colour)
                .child(crate::tr!(Edited))
        }))
        .child(
            div()
                .text_size(metrics.chat_timestamp_size())
                .line_height(metrics.chat_timestamp_line_height())
                .text_color(colour)
                .child(time),
        )
        .children(status.map(|status| bubble_status_ticks(status, metrics.icon_small(), cx)))
}

fn render_special_card(
    card: &rwhatsapp_core::MessageCard,
    chat_jid: SharedString,
    message_id: String,
    experimental_view_once: bool,
    view_once_resend_requested: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    use rwhatsapp_core::MessageCardKind;
    let is_view_once = card.kind == MessageCardKind::ViewOnce;
    let icon = match card.kind {
        MessageCardKind::Contact => Icon::new(ProductIcon::AddPerson),
        MessageCardKind::Location => Icon::new(gpui_component::IconName::Globe),
        MessageCardKind::Event => Icon::new(ProductIcon::Clock),
        MessageCardKind::GroupInvite => Icon::new(ProductIcon::Users),
        MessageCardKind::ViewOnce => Icon::new(ProductIcon::Lock),
    };
    let subtitle = if is_view_once && experimental_view_once {
        if view_once_resend_requested {
            Some("Asked phone · enable Android UserAgent in Settings for new view-once".to_string())
        } else {
            Some("Withheld by server · enable Android UserAgent in Settings for new view-once".to_string())
        }
    } else {
        card.subtitle.clone()
    };
    v_flex()
        .w_full()
        .min_w_0()
        .gap(metrics.space_sm())
        .p(metrics.space_md())
        .rounded(metrics.radius_md())
        .bg(cx.theme().secondary.opacity(0.65))
        .border_1()
        .border_color(cx.theme().border.opacity(0.6))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .gap(metrics.space_md())
                .child(
                    div()
                        .flex_shrink_0()
                        .size(gpui::px(36.0))
                        .rounded_full()
                        .bg(cx.theme().primary.opacity(0.18))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(if is_view_once {
                            div()
                                .text_size(metrics.text_body())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(cx.theme().primary)
                                .child("1")
                                .into_any_element()
                        } else {
                            icon.size(metrics.icon())
                                .text_color(cx.theme().primary)
                                .into_any_element()
                        }),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(gpui::px(2.0))
                        .child(
                            div()
                                .text_size(metrics.text_body())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .truncate()
                                .child(SharedString::from(card.title.clone())),
                        )
                        .when_some(subtitle, |el, sub| {
                            el.child(
                                div()
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(SharedString::from(sub)),
                            )
                        }),
                ),
        )
        .when(is_view_once && experimental_view_once, |el| {
            let btn_id = SharedString::from(format!("vo-resend-{message_id}"));
            let label = if view_once_resend_requested {
                "Retry phone resend (exp.)"
            } else {
                "Try phone resend (exp.)"
            };
            el.child(
                h_flex().w_full().justify_end().child(
                    Button::new(btn_id)
                        .label(label)
                        .outline()
                        .xsmall()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let chat = chat_jid.to_string();
                            let msg_id = message_id.clone();
                            entity.update(cx, |app, cx| {
                                app.request_view_once_resend(chat, msg_id, cx);
                            });
                        }),
                ),
            )
        })
}

fn render_link_preview(
    lp: &rwhatsapp_core::LinkPreview,
    message_id: &str,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let url = lp.url.clone();
    let domain = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .and_then(|rest| rest.split('/').next())
        .unwrap_or(&url)
        .to_string();
    let hover_bg = cx.theme().secondary.opacity(0.95);
    div()
        .id(SharedString::from(format!("link-preview-{message_id}")))
        .w_full()
        .min_w_0()
        .rounded(metrics.radius_sm())
        .bg(cx.theme().secondary.opacity(0.65))
        .border_l_3()
        .border_color(cx.theme().primary)
        .px(metrics.space_md())
        .py(metrics.space_sm())
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, _, cx| {
            cx.open_url(&url);
        })
        .child(
            v_flex()
                .w_full()
                .min_w_0()
                .gap(gpui::px(2.0))
                .when_some(lp.title.as_ref(), |el, title| {
                    el.child(
                        div()
                            .text_size(metrics.text_small())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(SharedString::from(title.clone())),
                    )
                })
                .when_some(lp.description.as_ref(), |el, desc| {
                    el.child(
                        div()
                            .text_size(metrics.text_micro())
                            .text_color(cx.theme().muted_foreground)
                            .whitespace_normal()
                            .child(SharedString::from(desc.clone())),
                    )
                })
                .child(
                    div()
                        .text_size(metrics.text_micro())
                        .text_color(cx.theme().primary)
                        .truncate()
                        .child(domain),
                ),
        )
}
