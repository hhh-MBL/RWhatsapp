//! Isolated input area component with its own Entity and render cycle.
//!
//! This component is designed for performance: when the user types,
//! only this component re-renders, NOT the parent app.

use std::time::Duration;

use wacore::time::Instant;

use gpui::{
    Animation, AnimationExt as _, App, Entity, EventEmitter, Focusable as _, Task, WeakEntity,
    Window, div, prelude::*,
};
use gpui_component::{
    ActiveTheme, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants},
    input::{Enter, InputEvent, Paste, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
};

use super::emoji_picker::{EmojiPicked, EmojiPicker};
use crate::components::{ProductIcon, parts};
use crate::platform::picker::AttachmentCategory;
use crate::theme::{ActiveProductTheme as _, Metrics};

#[path = "composer_picker.rs"]
mod composer_picker;
pub(crate) use composer_picker::{PickerItem, PickerRequest, PickerTab};

/// Events emitted by the input area to communicate with the parent app.
#[derive(Clone, Debug)]
pub enum InputAreaEvent {
    /// User wants to send the current message
    SendMessage(String),
    LoadPickerMedia(PickerTab),
    SendPickerMedia(PickerRequest),
    /// User picked an attachment category from the composer menu.
    ///
    /// Which conversation is the app's to know, and the files are chosen
    /// after the press — a dialog the composer neither owns nor waits for.
    AttachFiles(AttachmentCategory),
    Panel(crate::app::Panel),
    /// Ask the parent to paste clipboard media after it reserves the
    /// incoming-file slot.
    PasteMedia,
    /// User started PTT recording
    StartRecording,
    /// User stopped PTT recording (send the audio)
    StopRecording,
    /// Typing indicator: user started typing
    StartedTyping,
    /// Typing indicator: user stopped typing (timeout)
    StoppedTyping,
    /// User discarded the recording instead of sending it.
    CancelRecording,
    /// User dropped the reply they were composing.
    CancelReply,
    CancelEdit,
}

/// Typing indicator state with debouncing.
#[derive(Default)]
enum TypingState {
    #[default]
    Idle,
    /// Currently typing - stores the instant of the last keystroke
    Composing(Instant),
}

/// Timeout before sending "paused" after typing stops (matches WhatsApp Web)
const TYPING_PAUSED_TIMEOUT: Duration = Duration::from_millis(2500);

/// The message being replied to, while it is being composed.
#[derive(Clone, Debug)]
pub struct ReplyDraft {
    pub message_id: String,
    pub sender: String,
    pub sender_name: String,
    /// A display role, never a translated name stored in the outgoing quote.
    pub sender_is_self: bool,
    pub preview: String,
    /// What the message being answered *is*, so the quote sent to the other
    /// side is a photo rather than the word "Photo".
    ///
    /// The preview is a label a human reads; this is what the recipient's
    /// client draws. Dropped here, the kind-aware quote builder in the
    /// session had nothing to be aware of.
    pub kind: Option<rwhatsapp_core::QuotedKind>,
}

impl ReplyDraft {
    pub fn sender_label(&self, language: crate::i18n::Language) -> &str {
        if self.sender_is_self {
            language.text(crate::i18n::TextKey::You)
        } else {
            &self.sender_name
        }
    }
}

impl From<ReplyDraft> for rwhatsapp_core::QuotedMessage {
    /// One conversion, so the two send paths cannot disagree about what a
    /// reply quotes. They each built this by hand and both hard-coded the
    /// kind away, which left the kind-aware quote builder in the session
    /// with nothing to work from.
    fn from(draft: ReplyDraft) -> Self {
        Self {
            remote_jid: None,
            message_id: draft.message_id,
            sender: draft.sender,
            sender_name: draft.sender_name,
            preview: draft.preview,
            kind: draft.kind,
        }
    }
}

/// How far the field grows before it starts scrolling instead.
///
/// Five lines is the design's number, and it is about where a composer stops
/// being a composer: past that the message wants the whole pane, not a
/// growing strip pushing the conversation off the top.
const COMPOSER_MIN_ROWS: usize = 1;
const COMPOSER_MAX_ROWS: usize = 5;

/// Isolated input area view with its own render cycle.
/// When the user types, only this component re-renders.
pub struct InputAreaView {
    /// The field itself. A textarea rather than a single line: a message is
    /// not always one, and the design asks it to grow with what is typed.
    input: Entity<TextareaState>,
    emoji_picker: Entity<EmojiPicker>,
    emoji_open: bool,
    language: crate::i18n::Language,
    /// Whether PTT recording is active
    is_recording: bool,
    editing: bool,
    edit_pending: bool,
    picker_tab: PickerTab,
    picker_status: Option<String>,
    picker_items: Vec<PickerItem>,
    /// When the current recording started, for the elapsed counter.
    recording_started_at: Option<Instant>,
    /// Most recent input level, 0..=1, for the live meter.
    level: f32,
    /// The message being replied to, if any.
    reply: Option<ReplyDraft>,
    /// The slot height the layout allotted. `None` before the first layout
    /// pass, where the metrics' default is the right answer.
    height: Option<gpui::Pixels>,
    /// Pointer target size for this breakpoint — bigger on touch.
    touch_target: Option<gpui::Pixels>,
    /// Typing indicator state
    typing_state: TypingState,
    /// Task that monitors typing state
    #[allow(dead_code)]
    typing_monitor_task: Option<Task<()>>,
    /// Whether the composer's current text starts with a strong RTL character.
    composer_rtl: bool,
    /// Whether a voice note can be recorded here at all.
    ///
    /// Asked once rather than per frame: on the web the answer is whether the
    /// browser has an Opus encoder, which is a `AudioEncoder` constructed,
    /// configured and closed, real work, on every render of the composer,
    /// for a value that cannot change while the tab is open.
    can_record: bool,
    /// Group members available for `@` mention autocomplete.
    mention_candidates: Vec<MentionCandidate>,
    mention_media_cache: Option<std::sync::Arc<dyn crate::session::MediaCache>>,
    /// Active `@query` at the end of the composer input, if any.
    mention_query: Option<String>,
}

/// One row in the composer `@mention` autocomplete popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    pub jid: String,
    pub display: String,
    pub detail: String,
    pub avatar_key: Option<String>,
}

impl EventEmitter<InputAreaEvent> for InputAreaView {}

impl InputAreaView {
    pub fn init_bindings(cx: &mut App) {
        // Only this textarea treats Control+Enter as a newline. Other fields
        // retain the component library's secondary-confirm shortcut.
        cx.bind_keys([gpui::KeyBinding::new(
            "ctrl-enter",
            Enter {
                secondary: false,
                shift: true,
            },
            Some("MessageComposer > Input"),
        )]);
    }

    /// Create a new input area view
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Enter sends and Shift+Enter breaks the line, which is what
        // `submit_on_enter` means here; the field grows from one line to five
        // and scrolls past that rather than pushing the timeline off screen.
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(COMPOSER_MIN_ROWS, COMPOSER_MAX_ROWS)
                .submit_on_enter(true)
                .placeholder(crate::tr!(TypeAMessage))
        });

        // Subscribe to input events (for Enter key to send, etc.)
        cx.subscribe_in(&input, window, Self::handle_input_event)
            .detach();
        let emoji_picker = cx.new(|cx| EmojiPicker::new(window, cx));
        cx.subscribe_in(
            &emoji_picker,
            window,
            |this, _, event: &EmojiPicked, window, cx| {
                this.insert_emoji(event.0, window, cx);
            },
        )
        .detach();

        Self {
            input,
            emoji_picker,
            emoji_open: false,
            language: crate::i18n::Language::current(),
            is_recording: false,
            editing: false,
            edit_pending: false,
            picker_tab: PickerTab::Emoji,
            picker_status: None,
            picker_items: Vec::new(),
            recording_started_at: None,
            level: 0.0,
            reply: None,
            height: None,
            touch_target: None,
            typing_state: TypingState::default(),
            typing_monitor_task: None,
            composer_rtl: false,
            // Whether the browser has an Opus encoder, which is the one
            // thing that can make this control a promise it cannot keep.
            // Where it does, every arrangement a page can be in has somewhere
            // to send what it encodes: a daemon over the bridge, the tab
            // holding the account, or the page's own session.
            can_record: rwhatsapp_audio::can_record(),
            mention_candidates: Vec::new(),
            mention_media_cache: None,
            mention_query: None,
        }
    }

    /// Handle input events (Enter, Change, etc.)
    fn handle_input_event(
        &mut self,
        _input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { shift: false, .. } => {
                self.submit_input(window, cx);
            }
            InputEvent::Change => {
                // Handle typing indicator - minimal work, no notify unless direction or @mention flips.
                let text = self.input.read(cx).text().to_string();
                let next_rtl = super::text_direction::is_rtl_with_keyboard(&text);
                let next_query = if self.mention_candidates.is_empty() {
                    None
                } else {
                    active_mention_query(&text)
                };
                let mut changed = false;
                if next_rtl != self.composer_rtl {
                    self.composer_rtl = next_rtl;
                    changed = true;
                }
                if next_query != self.mention_query {
                    self.mention_query = next_query;
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
                self.on_keystroke(cx);
            }
            _ => {}
        }
    }

    pub fn set_mention_candidates(
        &mut self,
        candidates: Vec<MentionCandidate>,
        media_cache: Option<std::sync::Arc<dyn crate::session::MediaCache>>,
        cx: &mut Context<Self>,
    ) {
        let cache_changed = self.mention_media_cache.is_some() != media_cache.is_some();
        if self.mention_candidates == candidates && !cache_changed {
            return;
        }
        self.mention_candidates = candidates;
        self.mention_media_cache = media_cache;
        if self.mention_candidates.is_empty() {
            self.mention_query = None;
        } else {
            let text = self.input.read(cx).text().to_string();
            self.mention_query = active_mention_query(&text);
        }
        cx.notify();
    }

    fn insert_mention(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.input.read(cx).text().to_string();
        let next = if let Some(at_pos) = trailing_mention_start(&current) {
            format!("{}@{} ", &current[..at_pos], name)
        } else {
            format!("{current}@{name} ")
        };
        self.mention_query = None;
        let focus = self.input.read(cx).focus_handle(cx);
        let len = next.chars().count();
        self.input.update(cx, |input, cx| {
            input.set_value(next, window, cx);
            input.set_cursor_position(gpui_component::input::Position::new(0, len as u32), window, cx);
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn paste_image(&mut self, cx: &mut Context<Self>) {
        cx.emit(InputAreaEvent::PasteMedia);
    }

    /// Handle a keystroke - updates typing state
    /// Does NOT call cx.notify() to avoid triggering parent re-renders
    fn on_keystroke(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();

        match self.typing_state {
            TypingState::Idle => {
                // First keystroke - start typing
                self.typing_state = TypingState::Composing(now);
                // Emit event to parent (they handle their own notification)
                cx.emit(InputAreaEvent::StartedTyping);
                self.start_typing_monitor(cx);
            }
            TypingState::Composing(_) => {
                // Already typing - just update the timestamp (O(1), no allocations)
                // NO notification needed - just internal state update
                self.typing_state = TypingState::Composing(now);
            }
        }
    }

    /// Start the typing monitor task
    fn start_typing_monitor(&mut self, cx: &mut Context<Self>) {
        self.typing_monitor_task = Some(cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let mut delay = TYPING_PAUSED_TIMEOUT;
            loop {
                crate::platform::sleep(delay).await;

                let next_delay = entity
                    .update(cx, |view, cx| {
                        let TypingState::Composing(last_keystroke) = view.typing_state else {
                            return None;
                        };
                        let remaining =
                            TYPING_PAUSED_TIMEOUT.saturating_sub(last_keystroke.elapsed());
                        if remaining.is_zero() {
                            view.stop_typing_internal(cx);
                            None
                        } else {
                            Some(remaining)
                        }
                    })
                    .ok()
                    .flatten();

                let Some(remaining) = next_delay else {
                    break;
                };
                delay = remaining;
            }
        }));
    }

    fn stop_typing_internal(&mut self, cx: &mut Context<Self>) {
        if matches!(self.typing_state, TypingState::Composing(_)) {
            cx.emit(InputAreaEvent::StoppedTyping);
        }
        self.typing_state = TypingState::Idle;
        self.typing_monitor_task = None;
    }

    /// Reset typing state without emitting StoppedTyping (called by parent on
    /// chat switch, which routes the paused presence itself); otherwise the
    /// state machine would stay Composing and swallow the first keystroke's
    /// StartedTyping in the newly selected chat.
    /// The composer's focus target.
    ///
    /// Exposed as a handle rather than a `focus()` helper because focusing
    /// needs `&mut App`, which the caller already holds; returning the handle
    /// keeps this borrow read-only and lets the caller decide when to move
    /// focus.
    pub fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    pub fn reset_typing(&mut self) {
        self.typing_state = TypingState::Idle;
        self.typing_monitor_task = None;
    }

    /// Swap the composed text on chat switch: install the target chat's draft
    /// and hand the outgoing chat's draft back to the parent, so unsent text
    /// never rides along to a different recipient.
    pub fn swap_text(
        &mut self,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        self.close_picker();
        let old = self.input.read(cx).text().to_string();
        self.input.update(cx, |state, cx| {
            state.set_value(crate::emoji::content(new_text), window, cx);
        });
        self.composer_rtl = super::text_direction::is_rtl_with_keyboard(new_text);
        old
    }

    /// Read, trim-check, clear and emit the composed message (Enter and the
    /// send button share this path).
    fn submit_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_pending {
            return;
        }
        let text = self.input.read(cx).text().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.composer_rtl = super::text_direction::keyboard_is_rtl();
        self.stop_typing_internal(cx);
        self.close_picker();
        cx.emit(InputAreaEvent::SendMessage(text));
    }

    fn insert_emoji(&mut self, emoji: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_pending || self.is_recording {
            return;
        }
        self.input.update(cx, |state, cx| {
            // Replace uses the retained selection and the editor's atomic undo
            // transaction. set_value would discard both cursor and undo history.
            state
                .replace_with_token(
                    gpui_component::input::InlineToken::new("emoji", emoji),
                    window,
                    cx,
                )
                .expect("picker choices are valid single emoji tokens");
            state.focus(window, cx);
        });
        self.close_picker();
        self.on_keystroke(cx);
        cx.notify();
    }

    /// Toggle PTT recording
    fn toggle_recording(&mut self, cx: &mut Context<Self>) {
        if self.is_recording {
            cx.emit(InputAreaEvent::StopRecording);
        } else {
            cx.emit(InputAreaEvent::StartRecording);
        }
    }

    /// Abandon the recording without sending it.
    fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        self.recording_started_at = None;
        self.level = 0.0;
        cx.emit(InputAreaEvent::CancelRecording);
    }

    /// Tell the composer the layout's slot height, so it stops guessing.
    pub fn set_layout(
        &mut self,
        height: gpui::Pixels,
        touch_target: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        if self.height != Some(height) || self.touch_target != Some(touch_target) {
            self.height = Some(height);
            self.touch_target = Some(touch_target);
            cx.notify();
        }
    }

    pub fn set_recording(&mut self, is_recording: bool, cx: &mut Context<Self>) {
        if self.is_recording == is_recording {
            return;
        }
        self.is_recording = is_recording;
        self.close_picker();
        self.recording_started_at = is_recording.then(Instant::now);
        if !is_recording {
            self.level = 0.0;
        }
        cx.notify();
    }

    /// The live input level, 0..=1.
    pub fn set_level(&mut self, level: f32, cx: &mut Context<Self>) {
        self.level = level.clamp(0.0, 1.0);
        cx.notify();
    }

    pub fn set_edit_state(&mut self, editing: bool, pending: bool, cx: &mut Context<Self>) {
        self.editing = editing;
        self.edit_pending = pending;
        if pending {
            self.close_picker();
        }
        cx.notify();
    }

    pub fn set_reply(&mut self, reply: Option<ReplyDraft>, cx: &mut Context<Self>) {
        self.reply = reply;
        cx.notify();
    }

    fn clear_reply(&mut self, cx: &mut Context<Self>) {
        self.reply = None;
        cx.emit(InputAreaEvent::CancelReply);
        cx.notify();
    }

    /// `m:ss` since recording started.
    fn recording_elapsed(&self) -> String {
        let secs = self
            .recording_started_at
            .map(|start| start.elapsed().as_secs())
            .unwrap_or(0);
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

impl Render for InputAreaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = crate::i18n::Language::current();
        if self.language != language {
            self.language = language;
            self.input.update(cx, |input, cx| {
                input.set_placeholder(crate::tr!(TypeAMessage), window, cx)
            });
        }
        let is_recording = self.is_recording;
        let entity = cx.entity().clone();
        // The composer draws itself into the slot the layout gave it. Owning
        // a height constant of its own is what used to clip it by 6px on
        // mobile, where the layout said 56 and this said 62.
        let metrics = cx.product().metrics;
        let height = self.height.unwrap_or_else(|| metrics.composer_height());
        let control = self.touch_target.unwrap_or_else(|| metrics.avatar_header());

        div()
            // WhatsApp Desktop 2026 floating pill tray over the conversation ground.
            .min_h(gpui::px(54.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_center()
            .pt(gpui::px(4.0))
            .pb(gpui::px(8.0))
            .px(gpui::px(12.0))
            .bg(cx.theme().background)
            .children(self.editing.then(|| {
                let entity = entity.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(metrics.space_lg())
                    .pb(metrics.space_xs())
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().primary)
                    .child(if self.edit_pending {
                        crate::tr!(SavingEdit)
                    } else {
                        crate::tr!(EditingMessage)
                    })
                    .child(
                        Button::new("cancel-edit")
                            .ghost()
                            .label(crate::tr!(Cancel))
                            .disabled(self.edit_pending)
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |_, cx| cx.emit(InputAreaEvent::CancelEdit));
                            }),
                    )
            }))
            .children(
                self.mention_query
                    .as_deref()
                    .filter(|_| !self.mention_candidates.is_empty() && !is_recording)
                    .map(|q| {
                        render_mention_popup(
                            q,
                            &self.mention_candidates,
                            self.mention_media_cache.clone(),
                            entity.clone(),
                            metrics,
                            cx,
                        )
                    }),
            )
            .children(
                self.reply
                    .clone()
                    .filter(|_| !self.editing)
                    .map(|reply| render_reply_bar(reply, entity.clone(), metrics, cx)),
            )
            .child(if is_recording {
                self.render_recording(control, metrics, cx)
                    .into_any_element()
            } else {
                self.render_composer(control, metrics, cx)
                    .into_any_element()
            })
    }
}

impl InputAreaView {
    /// The ordinary state: attach, field, emoji, and either record or send.
    fn render_composer(
        &self,
        control: gpui::Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity().clone();
        let record_entity = entity.clone();
        let attach_entity = entity.clone();
        // Asked of the rope rather than of a copy of it. `text()` hands back
        // the document itself; `to_string` copied all of it, on every
        // keystroke, to answer whether the send button or the microphone
        // belongs here.
        let current_text = self.input.read(cx).text().to_string();
        let has_text = current_text.chars().any(|c| !c.is_whitespace());
        let composer_rtl = super::text_direction::is_rtl_with_keyboard(&current_text);

        let pill_bg = if cx.product().palette.is_dark() {
            cx.product().hsla(cx.product().palette.message_received)
        } else {
            cx.theme().popover
        };

        div()
            .key_context("MessageComposer")
            .on_modifiers_changed(cx.listener(|view, _, _, cx| {
                let text = view.input.read(cx).text().to_string();
                let next_rtl = super::text_direction::is_rtl_with_keyboard(&text);
                if next_rtl != view.composer_rtl {
                    view.composer_rtl = next_rtl;
                    cx.notify();
                }
            }))
            .on_action(|action: &Enter, _, cx| {
                if !action.shift {
                    // The textarea propagates submission. Consume it here so
                    // GPUI cannot also insert the key's newline as text input.
                    cx.stop_propagation();
                }
            })
            .flex()
            .items_center()
            .gap(metrics.space_xs())
            .px(metrics.space_xs())
            .py(metrics.space_sm())
            .rounded_full()
            .bg(pill_bg)
            .child(
                Button::new("attach")
                    .ghost()
                    .w(control)
                    .h(control)
                    .tooltip(crate::tr!(AttachAPhotoAVideoOrADocument))
                    .child(Icon::new(ProductIcon::Paperclip).size(metrics.toolbar_glyph()))
                    .rounded_full()
                    .disabled(self.editing)
                    .cursor_pointer()
                    .debug_selector(|| "attach-trigger".into())
                    .dropdown_menu(move |menu, _window, _cx| {
                        use crate::app::Panel;
                        let add_action = |kind: Panel, label: &'static str, color: u32| {
                            let entity = attach_entity.clone();
                            PopupMenuItem::new(label)
                                .icon(
                                    Icon::from(match kind {
                                        Panel::Camera => ProductIcon::Camera,
                                        Panel::Poll => ProductIcon::Grid,
                                        Panel::Share => ProductIcon::AddPerson,
                                        Panel::Event => ProductIcon::Clock,
                                        _ => ProductIcon::Sticker,
                                    })
                                    .text_color(gpui::rgb(color)),
                                )
                                .on_click(move |_, _, cx| {
                                    entity.update(cx, |_, cx| cx.emit(InputAreaEvent::Panel(kind)));
                                })
                        };
                        let photos_entity = attach_entity.clone();
                        let document_entity = attach_entity.clone();
                        menu.item(
                            PopupMenuItem::new(crate::tr!(Document))
                                .icon(
                                    Icon::from(ProductIcon::FileText)
                                        .text_color(gpui::rgb(0x7F66FF)),
                                )
                                .on_click(move |_, _window, cx| {
                                    document_entity.update(cx, |_view, cx| {
                                        cx.emit(InputAreaEvent::AttachFiles(
                                            AttachmentCategory::Document,
                                        ));
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new(crate::tr!(PhotosAndVideos))
                                .icon(
                                    Icon::from(ProductIcon::Image)
                                        .text_color(gpui::rgb(0x007BFC)),
                                )
                                .on_click(move |_, _window, cx| {
                                    photos_entity.update(cx, |_view, cx| {
                                        cx.emit(InputAreaEvent::AttachFiles(
                                            AttachmentCategory::PhotosVideos,
                                        ));
                                    });
                                }),
                        )
                        .item(add_action(Panel::Camera, "Camera", 0xFF2E74))
                        .item(add_action(Panel::Poll, "Poll", 0xFFBC38))
                        .item(add_action(Panel::Share, "Contact", 0x009DE2))
                        .item(add_action(Panel::Event, "Event", 0xFF2E74))
                        .item(add_action(Panel::Sticker, "New sticker", 0x02A698))
                    }),
            )
            .child(self.render_picker(control, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .capture_action::<Paste>(
                        cx.listener(|view, _: &Paste, _window, cx| view.paste_image(cx)),
                    )
                    .child(
                        Textarea::new(&self.input)
                            .appearance(false)
                            .bordered(false)
                            .when(composer_rtl, Styled::text_right)
                            .token(|token, window, cx| {
                                crate::emoji::picture(
                                    token.token().text(),
                                    token.line_height(),
                                    window,
                                    cx,
                                )
                                .when(token.is_selected(), |element| {
                                    element.bg(cx.theme().selection)
                                })
                            })
                            .readonly(self.edit_pending)
                            .w_full(),
                    ),
            )
            // Record or send, never both: circular WhatsApp green Send or Mic.
            .child(if has_text || self.editing {
                Button::new("send")
                    .child(
                        Icon::new(ProductIcon::Send)
                            .size(metrics.toolbar_glyph())
                            .text_color(cx.theme().primary_foreground),
                    )
                    .custom(parts::green_action(cx))
                    .bg(cx.theme().primary)
                    .rounded_full()
                    .tooltip(if self.editing {
                        crate::tr!(SaveEdit)
                    } else {
                        crate::tr!(Send)
                    })
                    .disabled(self.edit_pending || (self.editing && !has_text))
                    .w(control)
                    .h(control)
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |view, cx| view.submit_input(window, cx));
                    })
                    .into_any_element()
            } else {
                let can_record = self.can_record;
                Button::new("ptt")
                    .child(Icon::new(ProductIcon::Mic).size(metrics.toolbar_glyph()))
                    .ghost()
                    .rounded_full()
                    .disabled(!can_record || self.editing)
                    .tooltip(if can_record {
                        crate::tr!(HoldToRecordAVoiceMessage)
                    } else {
                        crate::tr!(VoiceMessagesCannotBeRecordedInThisBrowser)
                    })
                    .w(control)
                    .h(control)
                    .when(can_record, |button| {
                        button.cursor_pointer().on_click(move |_, _window, cx| {
                            record_entity.update(cx, |view, cx| view.toggle_recording(cx));
                        })
                    })
                    .into_any_element()
            })
    }

    /// Recording: elapsed time, a live level, and the two ways out.
    ///
    /// The old UI turned the microphone button red and said nothing else — no
    /// duration, no level, and no way to abandon a recording without sending
    /// it.
    fn render_recording(
        &self,
        control: gpui::Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity().clone();
        let cancel_entity = entity.clone();

        div()
            .flex()
            .items_center()
            .gap(metrics.space_lg())
            .child(
                parts::icon_button(
                    "cancel-recording",
                    Icon::new(ProductIcon::Trash),
                    crate::tr!(DiscardRecording),
                    control,
                )
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    cancel_entity.update(cx, |view, cx| view.cancel_recording(cx));
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics.space_md())
                    .child(
                        div()
                            .size(metrics.space_md())
                            .rounded_full()
                            .bg(cx.theme().danger)
                            .with_animation(
                                "ptt-recording-pulse",
                                Animation::new(Duration::from_millis(1000)).repeat(),
                                |el, delta| {
                                    let alpha = 0.28
                                        + 0.72 * (0.5 + 0.5 * (delta * std::f32::consts::TAU).cos());
                                    el.opacity(alpha)
                                },
                            ),
                    )
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(metrics.text_meta())
                            .text_color(cx.theme().foreground)
                            .child(self.recording_elapsed()),
                    ),
            )
            .child(render_level(self.level, metrics, cx))
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(parts::subtle(cx))
                    .child(crate::tr!(Recording)),
            )
            .child(
                Button::new("send-recording")
                    .icon(IconName::ArrowRight)
                    .primary()
                    .tooltip(crate::tr!(SendVoiceMessage))
                    .w(control)
                    .h(control)
                    .cursor_pointer()
                    .on_click(move |_, _window, cx| {
                        entity.update(cx, |view, cx| view.toggle_recording(cx));
                    }),
            )
    }
}

/// The live input level while recording.
fn render_level(level: f32, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    const BARS: usize = 16;
    let full = metrics.waveform_height();
    let level = level.clamp(0.0, 1.0);

    div()
        .flex_1()
        .h(full)
        .flex()
        .items_center()
        .gap(metrics.waveform_bar_gap())
        .children((0..BARS).map(move |ix| {
            // A fixed envelope scaled by the live level, so the bars move with
            // the voice without flickering randomly between frames.
            let position = (ix as f32 + 0.5) / BARS as f32;
            let envelope = 0.35 + 0.65 * (position * std::f32::consts::PI).sin();
            div()
                .w(metrics.waveform_bar_width())
                .h((full * envelope * level).max(metrics.bar_thin()))
                .rounded_full()
                .bg(cx.theme().primary)
        }))
}

/// The message being replied to, above the field, with a way to drop it.
fn trailing_mention_start(text: &str) -> Option<usize> {
    let last_ws = text
        .rfind(char::is_whitespace)
        .map(|i| i + text[i..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(0);
    let token = &text[last_ws..];
    if let Some(rest) = token.strip_prefix('@')
        && !rest.contains('@')
    {
        return Some(last_ws);
    }
    None
}

fn active_mention_query(text: &str) -> Option<String> {
    let start = trailing_mention_start(text)?;
    Some(text[start + 1..].to_lowercase())
}

fn render_mention_popup(
    query: &str,
    candidates: &[MentionCandidate],
    media_cache: Option<std::sync::Arc<dyn crate::session::MediaCache>>,
    entity: Entity<InputAreaView>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement {
    enum Row {
        All,
        Member(MentionCandidate),
    }
    let mut rows: Vec<Row> = Vec::new();
    if query.is_empty()
        || "all".starts_with(query)
        || "everyone".starts_with(query)
        || "כולם".starts_with(query)
    {
        rows.push(Row::All);
    }
    for cand in candidates {
        if query.is_empty()
            || cand.display.to_lowercase().contains(query)
            || cand.detail.to_lowercase().contains(query)
        {
            rows.push(Row::Member(cand.clone()));
            if rows.len() >= 14 {
                break;
            }
        }
    }
    let popover_bg = cx.theme().popover;
    let hover_bg = cx.theme().list_hover;
    let active_bg = cx.theme().list_active;
    div()
        .id("composer-mention-popup")
        .mb(metrics.space_xs())
        .max_h(gpui::px(300.0))
        .overflow_y_scroll()
        .rounded(metrics.radius_lg())
        .border_1()
        .border_color(cx.theme().border)
        .bg(popover_bg)
        .shadow_lg()
        .p(metrics.space_xs())
        .flex()
        .flex_col()
        .gap(gpui::px(2.0))
        .children(rows.into_iter().enumerate().map(move |(ix, row)| {
            let pick_entity = entity.clone();
            let (pick_name, primary_text, subtitle, avatar_el) = match row {
                Row::All => (
                    "all".to_string(),
                    "all".to_string(),
                    "Mention all members in this chat".to_string(),
                    div()
                        .size(gpui::px(36.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(cx.theme().secondary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(ProductIcon::Users)
                                .size(metrics.icon())
                                .text_color(cx.theme().muted_foreground),
                        )
                        .into_any_element(),
                ),
                Row::Member(m) => {
                    let avatar = crate::components::Avatar::new(
                        m.jid.clone(),
                        &m.display,
                        gpui::px(36.0),
                    )
                    .picture(m.avatar_key.clone(), media_cache.clone())
                    .on(popover_bg)
                    .into_any_element();
                    (m.display.clone(), m.display, m.detail, avatar)
                }
            };
            let is_highlighted = ix == 0;
            div()
                .id(gpui::SharedString::from(format!("mention-pick-{ix}")))
                .px(metrics.space_md())
                .py(metrics.space_sm())
                .rounded(metrics.radius_md())
                .when(is_highlighted, |el| el.bg(active_bg))
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| {
                    pick_entity.update(cx, |view, cx| {
                        view.insert_mention(&pick_name, window, cx);
                    });
                })
                .child(avatar_el)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(gpui::px(1.0))
                        .child(
                            div()
                                .text_size(metrics.text_body())
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(cx.theme().foreground)
                                .truncate()
                                .child(primary_text),
                        )
                        .when(!subtitle.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(subtitle),
                            )
                        }),
                )
        }))
}

fn render_reply_bar(
    reply: ReplyDraft,
    entity: Entity<InputAreaView>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let hue = cx.product().speaker(&reply.sender);
    let replying_to = crate::tr!(
        replying_to,
        reply.sender_label(crate::i18n::Language::current())
    );
    let summary = if reply.preview.is_empty() {
        reply
            .kind
            .map(|kind| crate::i18n::Language::current().quoted_kind(kind))
            .unwrap_or_default()
            .to_owned()
    } else {
        reply.preview
    };

    let is_rtl = super::text_direction::is_rtl(&summary);
    let card_bg = if cx.product().palette.is_dark() {
        cx.theme().secondary
    } else {
        cx.theme().popover
    };
    let make_bar = || {
        div()
            .w(metrics.selection_bar_width())
            .h(metrics.avatar_inline())
            .rounded_full()
            .flex_shrink_0()
            .bg(hue)
    };

    div()
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .mb(metrics.space_sm())
        .px(metrics.space_lg())
        .py(metrics.space_sm())
        .rounded(metrics.radius_lg())
        .bg(card_bg)
        .border_1()
        .border_color(cx.theme().border)
        .when(!is_rtl, |el| el.child(make_bar()))
        .child(
            parts::detail_stack()
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(hue)
                        .when(
                            is_rtl || super::text_direction::is_rtl(&replying_to),
                            Styled::text_right,
                        )
                        .child(replying_to),
                )
                .child(
                    parts::one_line()
                        .text_size(metrics.text_secondary())
                        .text_color(cx.theme().muted_foreground)
                        .when(is_rtl, Styled::text_right)
                        .child(summary),
                ),
        )
        .when(is_rtl, |el| el.child(make_bar()))
        .child(
            Button::new("cancel-reply")
                .icon(IconName::Close)
                .ghost()
                .xsmall()
                .tooltip(crate::tr!(CancelReply))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |view, cx| view.clear_reply(cx));
                }),
        )
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    use gpui::{
        AppContext as _, ClipboardItem, Entity, Image, ImageFormat, IntoElement, Keystroke,
        ParentElement, Render, Styled as _, Subscription, Window, div, px, size,
    };

    use super::{InputAreaEvent, InputAreaView, ReplyDraft};
    use crate::platform::picker::AttachmentCategory;

    struct ComposerHarness {
        input: Entity<InputAreaView>,
    }

    struct ComposerFixture {
        cx: gpui::HeadlessAppContext,
        window: gpui::WindowHandle<ComposerHarness>,
        input: Entity<InputAreaView>,
        paste_requests: Rc<RefCell<usize>>,
        _events: Subscription,
    }

    impl ComposerHarness {
        fn new(window: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
            let input = cx.new(|cx| InputAreaView::new(window, cx));
            Self { input }
        }
    }

    impl Render for ComposerHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div().size_full().child(self.input.clone())
        }
    }

    #[test]
    fn reply_drafts_keep_self_identity_separate_from_contact_names() {
        use crate::i18n::Language;
        let mut draft = ReplyDraft {
            message_id: "synthetic".into(),
            sender: "1@s.whatsapp.net".into(),
            sender_name: "Account owner".into(),
            sender_is_self: true,
            preview: String::new(),
            kind: None,
        };
        assert_eq!(draft.sender_label(Language::Portuguese), "Você");
        assert_eq!(draft.sender_label(Language::English), "You");
        let quote: rwhatsapp_core::QuotedMessage = draft.clone().into();
        assert_eq!(quote.sender_name, "Account owner");
        draft.sender_is_self = false;
        draft.sender_name = "Você".into();
        assert_eq!(draft.sender_label(Language::English), "Você");
    }

    fn setup() -> ComposerFixture {
        let mut cx = gpui::HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("DejaVu Sans")),
            Arc::new(crate::assets::Assets),
        );
        cx.update(|cx| {
            crate::platform::fonts::fonts(cx);
            gpui_component::init(cx);
            crate::theme::init(cx);
            crate::app::init_app_bindings(cx);
        });
        let window = cx
            .open_window(size(px(640.), px(120.)), |window, cx| {
                cx.new(|cx| ComposerHarness::new(window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        let input = window
            .update(&mut cx, |harness, _, _| harness.input.clone())
            .unwrap();
        let paste_requests = Rc::new(RefCell::new(0));
        let observed = paste_requests.clone();
        let events = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if matches!(event, InputAreaEvent::PasteMedia) {
                    *observed.borrow_mut() += 1;
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.read(cx).focus_handle(cx).focus(window, cx);
        })
        .unwrap();
        cx.run_until_parked();
        ComposerFixture {
            cx,
            window,
            input,
            paste_requests,
            _events: events,
        }
    }

    fn paste_shortcut() -> Keystroke {
        Keystroke::parse(if cfg!(target_os = "macos") {
            "cmd-v"
        } else {
            "ctrl-v"
        })
        .unwrap()
    }

    fn paste(cx: &mut gpui::HeadlessAppContext, window: &gpui::WindowHandle<ComposerHarness>) {
        cx.update_window((*window).into(), |_, window, cx| {
            window.dispatch_keystroke(paste_shortcut(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    struct VisualComposerFixture {
        cx: gpui::VisualTestContext,
        input: Entity<InputAreaView>,
        attachment_categories: Rc<RefCell<Vec<AttachmentCategory>>>,
        _events: Subscription,
    }

    fn visual_setup(cx: &mut gpui::TestAppContext) -> VisualComposerFixture {
        cx.update(|cx| {
            crate::platform::fonts::fonts(cx);
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut input_entity = None;
        let window = cx.open_window(size(px(640.), px(120.)), |window, cx| {
            let input = cx.new(|cx| InputAreaView::new(window, cx));
            input_entity = Some(input.clone());
            ComposerHarness { input }
        });
        let input = input_entity.expect("composer input should be created");
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        let attachment_categories = Rc::new(RefCell::new(Vec::new()));
        let observed = attachment_categories.clone();
        let events = cx.update(|_window, cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::AttachFiles(category) = event {
                    observed.borrow_mut().push(*category);
                }
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        VisualComposerFixture {
            cx,
            input,
            attachment_categories,
            _events: events,
        }
    }

    #[test]
    fn modified_enter_inserts_newlines_without_sending_and_plain_enter_sends_once() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text) = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.input.update(cx, |field, cx| {
                    field.set_value("hello", window, cx);
                    field.set_cursor_position(
                        gpui_component::input::Position::new(0, 5),
                        window,
                        cx,
                    );
                })
            });
        })
        .unwrap();
        for key in ["ctrl-enter", "shift-enter"] {
            cx.update_window(*window, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert!(sent.borrow().is_empty(), "{key} submitted the message");
        }
        cx.update(|cx| {
            assert_eq!(
                input.read(cx).input.read(cx).text().to_string(),
                "hello\n\n"
            )
        });
        cx.update_window(*window, |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(&*sent.borrow(), &["hello\n\n"]);
        cx.update(|cx| assert!(input.read(cx).input.read(cx).text().to_string().is_empty()));
    }

    #[test]
    fn emoji_replaces_selection_keeps_unicode_and_waits_for_explicit_send() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text) = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text("Olá world!", window, cx);
                view.input
                    .update(cx, |field, cx| field.set_selected_range(5..10, cx));
                view.emoji_open = true;
                view.insert_emoji("👩🏽‍💻", window, cx);
                assert!(!view.emoji_open);
                assert_eq!(view.input.read(cx).text().to_string(), "Olá 👩🏽‍💻!");
                // A second sequence goes after the first, before the suffix.
                view.insert_emoji("🇧🇷", window, cx);
                assert_eq!(view.input.read(cx).text().to_string(), "Olá 👩🏽‍💻🇧🇷!");
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert!(sent.borrow().is_empty());
        cx.update_window(*window, |_, window, cx| {
            window.dispatch_action(Box::new(gpui_component::input::Undo), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(input.read(cx).input.read(cx).text().to_string(), "Olá 👩🏽‍💻!");
        });
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.insert_emoji("🇧🇷", window, cx);
                view.submit_input(window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(&*sent.borrow(), &["Olá 👩🏽‍💻🇧🇷!"]);
    }

    #[test]
    fn emoji_cannot_change_a_pending_edit_and_chat_switch_closes_the_picker() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text("draft", window, cx);
                view.set_edit_state(true, true, cx);
                view.insert_emoji("❤️", window, cx);
                assert_eq!(view.input.read(cx).text().to_string(), "draft");
                view.emoji_open = true;
                assert_eq!(view.swap_text("other chat", window, cx), "draft");
                assert!(!view.emoji_open);
            });
        })
        .unwrap();
    }

    #[test]
    fn secondary_confirmation_still_submits_without_a_newline() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text) = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text("command send", window, cx);
            });
            if cfg!(target_os = "macos") {
                window.dispatch_keystroke(Keystroke::parse("cmd-enter").unwrap(), cx);
            } else {
                window.dispatch_action(
                    Box::new(gpui_component::input::Enter {
                        secondary: true,
                        shift: false,
                    }),
                    cx,
                );
            }
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(&*sent.borrow(), &["command send"]);
    }

    #[test]
    fn focused_composer_requests_a_clipboard_media_read() {
        let ComposerFixture {
            mut cx,
            window,
            paste_requests,
            _events,
            ..
        } = setup();
        let bytes = vec![1, 2, 3, 4];
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem::new_image(&Image {
                format: ImageFormat::Png,
                bytes: bytes.clone(),
                id: 0,
            }));
        });

        paste(&mut cx, &window);

        // The full app fixture checks the actual clipboard bytes. This
        // isolated composer requests the parent to read only after it has
        // reserved a slot, never reading paths here before that decision.
        assert_eq!(*paste_requests.borrow(), 1);
    }

    #[test]
    fn focused_composer_still_pastes_text_once() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            paste_requests,
            _events,
            ..
        } = setup();
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("hello".into())));

        paste(&mut cx, &window);

        cx.update(|cx| assert_eq!(input.read(cx).input.read(cx).text(), "hello"));
        assert_eq!(*paste_requests.borrow(), 1);
    }

    #[gpui::test]
    fn emoji_picker_opens_searches_and_returns_text_to_the_composer(
        test_cx: &mut gpui::TestAppContext,
    ) {
        let VisualComposerFixture { mut cx, input, .. } = visual_setup(test_cx);
        let trigger = cx
            .debug_bounds("emoji-trigger")
            .expect("emoji button is visible");
        cx.update(|window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text("hello world", window, cx);
                view.input
                    .update(cx, |field, cx| field.set_selected_range(6..11, cx));
                view.focus_handle(cx).focus(window, cx);
            })
        });
        cx.simulate_click(trigger.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert!(input.read(cx).emoji_open));
        cx.simulate_keystrokes("rocket");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let view = input.read(cx);
            assert!(!view.emoji_open);
            assert_eq!(view.input.read(cx).text().to_string(), "hello 🚀");
            assert!(view.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn attachment_menu_stays_silent_until_a_category_is_confirmed(
        test_cx: &mut gpui::TestAppContext,
    ) {
        let VisualComposerFixture {
            mut cx,
            attachment_categories,
            _events,
            ..
        } = visual_setup(test_cx);

        let attach = cx
            .debug_bounds("attach-trigger")
            .expect("attachment button should be rendered");
        cx.simulate_click(attach.center(), gpui::Modifiers::default());
        cx.run_until_parked();

        assert!(
            attachment_categories.borrow().is_empty(),
            "opening the category menu must not emit an attachment event"
        );

        // The menu is keyboard-focused on open. Its first item is Document,
        // matching the user-facing menu order and preserving keyboard access.
        cx.simulate_keystrokes("home enter");
        cx.run_until_parked();

        assert_eq!(
            attachment_categories.borrow().as_slice(),
            [AttachmentCategory::Document]
        );

        cx.simulate_click(attach.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("home down enter");
        cx.run_until_parked();
        assert_eq!(
            attachment_categories.borrow().as_slice(),
            [
                AttachmentCategory::Document,
                AttachmentCategory::PhotosVideos
            ]
        );
    }
}
