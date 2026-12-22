//! A picture at the size of the window.
//!
//! Covers the app rather than floating over it: looking at a photo is a mode,
//! not a panel, and a scrim that leaves the conversation half-readable
//! underneath invites clicking through to it by accident.

use crate::retained_image::RetainedImage;
use std::sync::Arc;
use std::time::Duration;

use gpui::StyledImage as _;
use gpui::{
    Animation, AnimationExt as _, App, Entity, InteractiveElement, IntoElement, ParentElement,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, div, img,
    prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::spinner::Spinner;
use gpui_component::{Disableable as _, FocusTrapElement as _, Icon, IconName, Sizable as _};

use crate::app::{
    MediaViewer, VIEWER_CONTEXT, ViewerCopy, ViewerNext, ViewerPrev, ViewerSave, ViewerTogglePlay,
    ViewerZoomIn, ViewerZoomOut, ViewerZoomReset, WhatsAppApp,
};
use crate::components::ProductIcon;
use crate::components::parts;
use crate::theme::Metrics;
use crate::utils::format_list_time;
use crate::video::VideoPlayerState;

/// How much of a caption the viewer shows before it scrolls, in multiples of
/// its own type size.
///
/// A caption is the sender's text and has no length limit, so this is what
/// keeps the picture from being pushed off its own screen. Roughly six lines
/// at the usual line height, which is most captions whole.
pub(crate) const CAPTION_LINES: f32 = 9.0;
use rwhatsapp_core::{ChatMessage, MediaType};

/// What the viewer needs that only the app can resolve.
pub struct ViewerProps {
    pub message: ChatMessage,
    /// The decoded image, when the app's cache has one. Video shows its
    /// current frame instead.
    pub image: Option<RetainedImage>,
    pub frame: Option<Arc<RenderImage>>,
    pub video_state: Option<VideoPlayerState>,
    pub video_progress: f32,
    pub is_loading: bool,
    pub author: SharedString,
}

pub fn render_media_viewer(
    viewer: &MediaViewer,
    props: ViewerProps,
    entity: Entity<WhatsAppApp>,
    focus_handle: &gpui::FocusHandle,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let scrim_entity = entity.clone();
    let key_prev_entity = entity.clone();
    let key_next_entity = entity.clone();
    let key_copy_entity = entity.clone();
    let key_save_entity = entity.clone();
    let key_zoom_in_entity = entity.clone();
    let key_zoom_out_entity = entity.clone();
    let key_zoom_reset_entity = entity.clone();
    let key_play_entity = entity.clone();
    let wheel_entity = entity.clone();
    let prev_entity = entity.clone();
    let next_entity = entity.clone();
    let bar_entity = entity.clone();
    let video_entity = entity;
    let message_id = props.message.id.clone();
    let copy_id = message_id.clone();
    let save_id = message_id.clone();
    let play_id = message_id.clone();
    let video_btn_id = message_id.clone();
    let can_step = viewer.can_step();
    let zoom = viewer.zoom;
    let position: Option<SharedString> = viewer.position().map(Into::into);
    let is_video = props
        .message
        .media
        .as_ref()
        .is_some_and(|media| media.media_type == MediaType::Video);
    let video_downloadable = props
        .message
        .media
        .as_ref()
        .and_then(|media| media.downloadable.clone());
    let key_video_dl = video_downloadable.clone();
    let has_bytes = props
        .message
        .media
        .as_ref()
        .is_some_and(|media| !media.data.is_empty() && !media.data_is_preview);
    let caption: Option<SharedString> = props
        .message
        .media
        .as_ref()
        .and_then(|media| media.caption.clone())
        .filter(|caption| !caption.is_empty())
        .or_else(|| Some(props.message.content.clone()).filter(|content| !content.is_empty()))
        .map(Into::into);
    let when: SharedString = format_list_time(&props.message.timestamp).into();

    div()
        .id("media-viewer")
        .key_context(VIEWER_CONTEXT)
        .track_focus(focus_handle)
        // The viewer is modal, so it has to actually *be* a lid. It covers
        // the window, but covering is only paint: a wheel event over the
        // scrim still reached the timeline underneath and scrolled the
        // conversation nobody could see. Swallowing it here is what makes the
        // picture the only thing on screen that responds.
        .on_scroll(move |event, _window, cx| {
            cx.stop_propagation();
            if !is_video {
                let dy: f32 = event.delta.pixel_delta(gpui::px(20.0)).y.into();
                if dy.abs() > 0.1 {
                    let step = if dy > 0.0 { 0.25 } else { -0.25 };
                    wheel_entity.update(cx, |app, cx| app.zoom_media_viewer(step, cx));
                }
            }
        })
        // Mouse-up is where GPUI synthesizes click handlers. Stop both halves
        // of the pointer sequence at the modal, after a child control has had
        // its own chance to act, and occlude overlapping hitboxes behind it.
        .on_mouse_down(gpui::MouseButton::Left, |_, _window, cx| {
            cx.stop_propagation();
        })
        .on_mouse_up(gpui::MouseButton::Left, |_, _window, cx| {
            cx.stop_propagation();
        })
        .on_click(|_, _window, cx| cx.stop_propagation())
        .occlude()
        .on_action(move |_: &ViewerPrev, _window, cx| {
            key_prev_entity.update(cx, |app, cx| app.step_media_viewer(false, cx));
        })
        .on_action(move |_: &ViewerNext, _window, cx| {
            key_next_entity.update(cx, |app, cx| app.step_media_viewer(true, cx));
        })
        .on_action(move |_: &ViewerCopy, _window, cx| {
            key_copy_entity.update(cx, |app, cx| app.copy_media(&copy_id, cx));
        })
        .on_action(move |_: &ViewerSave, _window, cx| {
            key_save_entity.update(cx, |app, cx| app.save_media(&save_id, cx));
        })
        .on_action(move |_: &ViewerZoomIn, _window, cx| {
            if !is_video {
                key_zoom_in_entity.update(cx, |app, cx| app.zoom_media_viewer(0.25, cx));
            }
        })
        .on_action(move |_: &ViewerZoomOut, _window, cx| {
            if !is_video {
                key_zoom_out_entity.update(cx, |app, cx| app.zoom_media_viewer(-0.25, cx));
            }
        })
        .on_action(move |_: &ViewerZoomReset, _window, cx| {
            if !is_video {
                key_zoom_reset_entity.update(cx, |app, cx| app.reset_media_viewer_zoom(cx));
            }
        })
        .on_action(move |_: &ViewerTogglePlay, _window, cx| {
            if is_video {
                if let Some(dl) = key_video_dl.clone() {
                    key_play_entity.update(cx, |app, cx| app.toggle_video(play_id.clone(), dl, cx));
                }
            }
        })
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        // Nearly opaque rather than a light wash: the point is that nothing
        // else is competing with the picture.
        .bg(parts::scrim(cx).opacity(0.92))
        .child(render_bar(
            props.author,
            when,
            position,
            is_video,
            zoom,
            has_bytes,
            has_bytes || video_downloadable.as_ref().is_some_and(|d| !d.is_thumbnail),
            bar_entity,
            message_id.clone(),
            metrics,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .child(step_button(
                    "viewer-prev",
                    IconName::ChevronLeft,
                    crate::tr!(Previous),
                    can_step,
                    move |cx| {
                        prev_entity.update(cx, |app, cx| app.step_media_viewer(false, cx));
                    },
                ))
                .child(
                    // Clicking the empty space around the picture closes the
                    // viewer, the way every picture viewer behaves; clicking
                    // the picture itself does not, so a mis-aimed drag on it
                    // is not a dismissal.
                    div()
                        .id("viewer-scrim")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            scrim_entity.update(cx, |app, cx| {
                                app.close_media_viewer(cx);
                            });
                        })
                        .child(
                            // The picture swallows its own clicks. Without
                            // this they bubble to the scrim and dismiss the
                            // viewer, so a mis-aimed drag on the photo closes
                            // the thing being looked at.
                            div()
                                .id("viewer-frame")
                                .flex()
                                .max_w_full()
                                .max_h_full()
                                .on_click(|_, _window, cx| cx.stop_propagation())
                                .child(render_frame(
                                    props.image,
                                    props.frame,
                                    is_video,
                                    zoom,
                                    props.is_loading,
                                    metrics,
                                    cx,
                                )),
                        ),
                )
                .child(step_button(
                    "viewer-next",
                    IconName::ChevronRight,
                    crate::tr!(Next),
                    can_step,
                    move |cx| {
                        next_entity.update(cx, |app, cx| app.step_media_viewer(true, cx));
                    },
                )),
        )
        .when(is_video, |el| {
            let is_playing = matches!(props.video_state, Some(VideoPlayerState::Playing));
            let pct = (props.video_progress.clamp(0.0, 1.0) * 100.0).round() as u32;
            let on_scrim = parts::on_scrim(cx);
            let accent = cx.theme().primary;
            let dl = video_downloadable.clone();
            el.child(
                div()
                    .id("viewer-video-controls")
                    .flex_shrink_0()
                    .px(metrics.space_xxxl())
                    .py(metrics.space_md())
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w(gpui::px(520.0))
                            .max_w_full()
                            .px(metrics.space_lg())
                            .py(metrics.space_sm())
                            .rounded_full()
                            .bg(on_scrim.opacity(0.10))
                            .flex()
                            .items_center()
                            .gap(metrics.space_md())
                            .child(
                                Button::new("viewer-video-toggle")
                                    .ghost()
                                    .xsmall()
                                    .rounded_full()
                                    .label(if is_playing { "Pause" } else { "Play" })
                                    .tooltip("Play / Pause (Space)")
                                    .cursor_pointer()
                                    .on_click(move |_, _window, cx| {
                                        if let Some(dl) = dl.clone() {
                                            video_entity.update(cx, |app, cx| {
                                                app.toggle_video(video_btn_id.clone(), dl, cx);
                                            });
                                        }
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(gpui::px(6.0))
                                    .rounded_full()
                                    .bg(on_scrim.opacity(0.22))
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(accent)
                                            .w(gpui::relative(props.video_progress.clamp(0.0, 1.0))),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(metrics.text_meta())
                                    .text_color(on_scrim.opacity(0.8))
                                    .child(format!("{pct}%")),
                            ),
                    ),
            )
        })
        .children(caption.map(|caption| {
            // Bounded, and scrolled past that. A caption is the sender's text
            // with no length limit, and a band that refuses to shrink pushes
            // the picture's own `flex_1 min_h_0` pane to zero: the photo
            // vanishes, the caption fills the screen, and what does not fit
            // is cut off the bottom with no way to reach it.
            div()
                .id("viewer-caption")
                .flex_shrink_0()
                .max_h(metrics.text_secondary() * CAPTION_LINES)
                .overflow_y_scroll()
                .px(metrics.space_xxxl())
                .py(metrics.space_xl())
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(metrics.reading_width())
                        .text_size(metrics.text_secondary())
                        .text_color(parts::on_scrim(cx))
                        .child(caption),
                )
        }))
        // And the same for the keyboard: Tab inside a modal cycles its own
        // controls rather than walking into the chat list behind it.
        .focus_trap("media-viewer-trap", focus_handle)
        .with_animation(
            SharedString::from(format!("media-viewer-open-{message_id}")),
            Animation::new(Duration::from_millis(180)),
            |el, delta| {
                let eased = 1.0 - (1.0 - delta).powi(3);
                el.opacity(eased)
            },
        )
}

/// Who sent it, when, and the actions available on this media item.
#[allow(clippy::too_many_arguments)]
fn render_bar(
    author: SharedString,
    when: SharedString,
    position: Option<SharedString>,
    is_video: bool,
    zoom: f32,
    has_bytes: bool,
    can_save: bool,
    entity: Entity<WhatsAppApp>,
    message_id: String,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let on_scrim = parts::on_scrim(cx);
    let zoom_out_entity = entity.clone();
    let zoom_reset_entity = entity.clone();
    let zoom_in_entity = entity.clone();
    let reply_entity = entity.clone();
    let copy_entity = entity.clone();
    let save_entity = entity.clone();
    let open_entity = entity.clone();
    let close_entity = entity;
    let reply_id = message_id.clone();
    let copy_id = message_id.clone();
    let save_id = message_id.clone();
    let open_id = message_id;
    let zoom_pct = (zoom * 100.0).round() as u32;

    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .px(metrics.space_xxl())
        .py(metrics.space_lg())
        .child(
            parts::detail_stack()
                .child(
                    parts::one_line()
                        .text_size(metrics.text_secondary())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(on_scrim)
                        .child(author),
                )
                .child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(metrics.text_meta())
                        .text_color(on_scrim.opacity(0.7))
                        .child(when),
                ),
        )
        .children(position.map(|position| {
            div()
                .flex_shrink_0()
                .mr(metrics.space_md())
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(metrics.text_meta())
                .text_color(on_scrim.opacity(0.7))
                .child(position)
        }))
        .when(!is_video, |el| {
            el.child(
                Button::new("viewer-zoom-out")
                    .ghost()
                    .xsmall()
                    .label("-")
                    .tooltip("Zoom out (-)")
                    .cursor_pointer()
                    .on_click(move |_, _window, cx| {
                        zoom_out_entity.update(cx, |app, cx| app.zoom_media_viewer(-0.25, cx));
                    }),
            )
            .child(
                Button::new("viewer-zoom-reset")
                    .ghost()
                    .xsmall()
                    .label(format!("{zoom_pct}%"))
                    .tooltip("Reset zoom (0)")
                    .cursor_pointer()
                    .on_click(move |_, _window, cx| {
                        zoom_reset_entity.update(cx, |app, cx| app.reset_media_viewer_zoom(cx));
                    }),
            )
            .child(
                Button::new("viewer-zoom-in")
                    .ghost()
                    .xsmall()
                    .label("+")
                    .tooltip("Zoom in (+)")
                    .cursor_pointer()
                    .on_click(move |_, _window, cx| {
                        zoom_in_entity.update(cx, |app, cx| app.zoom_media_viewer(0.25, cx));
                    }),
            )
        })
        .child(
            Button::new("viewer-reply")
                .ghost()
                .xsmall()
                .label("Reply")
                .tooltip("Reply to this message")
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    reply_entity.update(cx, |app, cx| {
                        app.close_media_viewer(cx);
                        app.begin_reply(&reply_id, window, cx);
                    });
                }),
        )
        .child(
            Button::new("viewer-copy")
                .icon(Icon::new(IconName::Copy))
                .ghost()
                .disabled(!has_bytes)
                .tooltip("Copy (Ctrl+C)")
                .when(has_bytes, |button| button.cursor_pointer())
                .on_click(move |_, _window, cx| {
                    copy_entity.update(cx, |app, cx| app.copy_media(&copy_id, cx));
                }),
        )
        .child(
            Button::new("viewer-save")
                .icon(Icon::new(IconName::ArrowDown))
                .ghost()
                .disabled(!can_save)
                .tooltip(if can_save {
                    "Download / Save (Ctrl+S)".to_string()
                } else {
                    crate::tr!(NothingToSaveThisFileCouldNotBeRead).to_string()
                })
                .when(can_save, |button| button.cursor_pointer())
                .on_click(move |_, _window, cx| {
                    save_entity.update(cx, |app, cx| app.save_media(&save_id, cx));
                }),
        )
        .child(
            Button::new("viewer-open-external")
                .icon(Icon::new(IconName::ExternalLink))
                .ghost()
                .disabled(!has_bytes)
                .tooltip("Open in default app")
                .when(has_bytes, |button| button.cursor_pointer())
                .on_click(move |_, _window, cx| {
                    open_entity.update(cx, |app, cx| app.open_media_external(&open_id, cx));
                }),
        )
        .child(
            Button::new("viewer-close")
                .icon(Icon::new(IconName::Close))
                .ghost()
                .tooltip("Close (Esc)")
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    close_entity.update(cx, |app, cx| {
                        app.close_media_viewer(cx);
                    });
                }),
        )
}

/// The picture itself, contained so nothing is cropped.
fn render_frame(
    image: Option<RetainedImage>,
    frame: Option<Arc<RenderImage>>,
    is_video: bool,
    zoom: f32,
    is_loading: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    if let Some(frame) = frame {
        return img(crate::video::video_image(frame))
            .max_w_full()
            .max_h_full()
            .object_fit(gpui::ObjectFit::Contain)
            .rounded(metrics.radius_md())
            .into_any_element();
    }
    if let Some(image) = image {
        let base_w = gpui::px(760.0 * zoom);
        let base_h = gpui::px(580.0 * zoom);
        let el = img(image.source(false))
            .object_fit(gpui::ObjectFit::Contain)
            .rounded(metrics.radius_md());
        return if (zoom - 1.0).abs() > 0.01 {
            el.w(base_w).h(base_h).into_any_element()
        } else {
            el.max_w_full().max_h_full().into_any_element()
        };
    }

    if is_loading {
        return div()
            .id("viewer-loading")
            .debug_selector(|| "viewer-loading".into())
            .flex()
            .flex_col()
            .items_center()
            .gap(metrics.space_lg())
            .child(
                Spinner::new()
                    .small()
                    .color(parts::on_scrim(cx).opacity(0.6)),
            )
            .child(
                div()
                    .text_size(metrics.text_secondary())
                    .text_color(parts::on_scrim(cx).opacity(0.6))
                    .child(crate::tr!(LoadingImage)),
            )
            .into_any_element();
    }

    // Bytes the viewer cannot decode. Saying so beats an empty black screen
    // that reads as a hung window.
    div()
        .id("viewer-unavailable")
        .debug_selector(|| "viewer-unavailable".into())
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_lg())
        .child(
            Icon::new(if is_video {
                ProductIcon::Film
            } else {
                ProductIcon::Image
            })
            .size(metrics.icon())
            .text_color(parts::on_scrim(cx).opacity(0.6)),
        )
        .child(
            div()
                .text_size(metrics.text_secondary())
                .text_color(parts::on_scrim(cx).opacity(0.6))
                .child(crate::tr!(ThisFileCannotBeShownHere)),
        )
        .into_any_element()
}

fn step_button<F: Fn(&mut App) + 'static>(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    enabled: bool,
    on_click: F,
) -> impl IntoElement + use<F> {
    Button::new(id)
        .icon(Icon::new(icon))
        .ghost()
        .large()
        .tooltip(tooltip)
        .disabled(!enabled)
        .when(enabled, |button| button.cursor_pointer())
        .on_click(move |_, _window, cx| on_click(cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ActiveProductTheme as _;
    use gpui::{Context, Render, Window};

    struct Fixture {
        loading: bool,
    }
    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            render_frame(
                None,
                None,
                false,
                1.0,
                self.loading,
                cx.product().metrics,
                cx,
            )
        }
    }

    #[gpui::test]
    fn loading_is_replaced_by_a_terminal_error_when_the_read_fails(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let (fixture, cx) = cx.add_window_view(|_, _| Fixture { loading: true });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("viewer-loading").is_some());
        assert!(cx.debug_bounds("viewer-unavailable").is_none());
        fixture.update(cx, |fixture, cx| {
            fixture.loading = false;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("viewer-loading").is_none());
        assert!(cx.debug_bounds("viewer-unavailable").is_some());
    }
}
