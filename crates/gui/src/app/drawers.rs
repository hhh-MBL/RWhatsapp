//! Official WhatsApp Desktop right-side drawers and Starred Messages — 1:1 mirror of
//! `WAWebChatInfoDrawerRow`, `WAWebChatInfoActionButton`, `WAWebChatInfoFavoritesSection`,
//! `WAWebChatInfoClearChatSection`, `WAWebChatInfoExportChatSection`, `WAWebMessageInfo`,
//! and `WAWebStarred` using the exact WDS SVG icons extracted from WhatsApp Desktop.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Hsla, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
    div, img, prelude::FluentBuilder as _, px, rgb,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Icon, IconName, Sizable as _};
use rwhatsapp_core::{ChatMessage, MediaType, MessageStatus};
use rwhatsapp_ipc::wire::request::ClientRequest as Req;

use super::{ChatOpen, Panel, WhatsAppApp};
use crate::components::{Avatar, ProductIcon, parts, status_ticks, text_direction};
use crate::theme::ActiveProductTheme as _;
use crate::utils::{format_list_time, format_time_local};

/// Official WhatsApp Desktop dark Contact Info colors.
const CHAT_MEDIA_DRAWER_LIMIT: usize = 120;

const WA_PILL_BG_DARK: u32 = 0x262828;
const WA_PILL_HOVER_DARK: u32 = 0x323535;
const WA_DANGER_CORAL: u32 = 0xF15C6D;

/// Tabs inside the per-chat Media, links and docs drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatMediaTab {
    Media,
    Docs,
    Links,
}

/// Which right-side WhatsApp Desktop drawer is currently open beside the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RightDrawer {
    ChatInfo(String),
    ChatMedia {
        chat_jid: String,
        tab: ChatMediaTab,
    },
    MessageInfo {
        chat_jid: String,
        message_id: String,
    },
    Reactions {
        chat_jid: String,
        message_id: String,
        filter_emoji: Option<String>,
    },
    StarredMessages,
    #[cfg(windows)]
    Transcript { request: String, text: String, ready: bool },
}

/// Cached full-history media/docs index & decoded thumbnails for a chat,
/// queried directly from the daemon's SQLite store via `Req::SearchMessages`.
#[derive(Default)]
pub(super) struct ChatMediaIndex {
    pub messages: Vec<rwhatsapp_ipc::wire::dto::MessageDto>,
    pub thumbnails: HashMap<String, Arc<gpui::RenderImage>>,
    pub local_paths: HashMap<String, PathBuf>,
    pub hydrating_thumbs: bool,
    pub loading: bool,
    pub loaded: bool,
}

/// Locally persisted set of `(chat_jid, message_id)` pairs starred by the user.
#[derive(Debug, Default)]
pub(super) struct StarredStore {
    items: HashSet<(String, String)>,
}

impl StarredStore {
    pub(super) fn load() -> Self {
        let Some(path) = starred_store_path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let parsed: Vec<(String, String)> = serde_json::from_str(&raw).unwrap_or_default();
        Self {
            items: parsed.into_iter().collect(),
        }
    }

    fn save(&self) {
        let Some(path) = starred_store_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut list: Vec<(&str, &str)> = self
            .items
            .iter()
            .map(|(j, m)| (j.as_str(), m.as_str()))
            .collect();
        list.sort_unstable();
        if let Ok(json) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(path, json);
        }
    }

    pub(super) fn contains(&self, chat_jid: &str, message_id: &str) -> bool {
        self.items
            .contains(&(chat_jid.to_string(), message_id.to_string()))
    }

    pub(super) fn toggle(&mut self, chat_jid: String, message_id: String) -> bool {
        let key = (chat_jid, message_id);
        let now_starred = if self.items.contains(&key) {
            self.items.remove(&key);
            false
        } else {
            self.items.insert(key);
            true
        };
        self.save();
        now_starred
    }

    pub(super) fn count_in(&self, chat_jid: &str) -> usize {
        self.items.iter().filter(|(j, _)| j == chat_jid).count()
    }
}

fn starred_store_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|base| base.join("RWhatsapp").join("starred-messages.json"))
}

fn drawer_thumb_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|base| base.join("RWhatsapp").join("drawer-thumbs"))
}

fn safe_thumb_path(msg_id: &str) -> Option<PathBuf> {
    let dir = drawer_thumb_dir()?;
    let safe: String = msg_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    Some(dir.join(format!("{safe}.jpg")))
}

fn decode_render_thumb(bytes: &[u8]) -> Option<Arc<gpui::RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.no_limits();
    let decoded_img = reader.decode().ok()?;
    let thumb = decoded_img.thumbnail(240, 240).to_rgba8();
    let (w, h) = (thumb.width(), thumb.height());
    let mut bgra = thumb.into_raw();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(w, h, bgra)?;
    let frame = image::Frame::new(buf);
    Some(Arc::new(gpui::RenderImage::new(vec![frame])))
}

fn extract_video_first_frame(video_path: &std::path::Path, out_jpg: &std::path::Path) -> bool {
    if let Some(parent) = out_jpg.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-y", "-v", "error", "-i"])
        .arg(video_path)
        .args(["-frames:v", "1", "-vf", "scale=240:-1"])
        .arg(out_jpg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.status().map(|s| s.success()).unwrap_or(false) && out_jpg.is_file()
}

/// Format a WhatsApp phone JID the same way WhatsApp Desktop formats international numbers
/// (e.g., `972559367898@s.whatsapp.net` -> `+972 55-936-7898`).
fn formatted_phone_from_jid(jid: &str) -> Option<String> {
    let parsed = jid.parse::<wacore_binary::jid::Jid>().ok()?;
    if !parsed.is_pn() || parsed.user.is_empty() {
        return None;
    }
    let u = &parsed.user;
    if u.starts_with("972") && u.len() == 12 {
        return Some(format!("+972 {}-{}-{}", &u[3..5], &u[5..8], &u[8..12]));
    }
    if u.starts_with('1') && u.len() == 11 {
        return Some(format!("+1 ({}) {}-{}", &u[1..4], &u[4..7], &u[7..11]));
    }
    Some(format!("+{u}"))
}

fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn message_preview_text(msg: &ChatMessage) -> String {
    if !msg.content.trim().is_empty() {
        return msg.content.clone();
    }
    if let Some(media) = &msg.media {
        return match media.media_type {
            MediaType::Image => "Photo".to_string(),
            MediaType::Video => "Video".to_string(),
            MediaType::Audio => "Voice message".to_string(),
            MediaType::Document => media
                .file_name
                .clone()
                .unwrap_or_else(|| "Document".to_string()),
            MediaType::Sticker => "Sticker".to_string(),
        };
    }
    if msg.poll.is_some() {
        return "Poll".to_string();
    }
    "Message".to_string()
}

impl WhatsAppApp {
    pub fn open_chat_info(&mut self, chat_jid: String, cx: &mut Context<Self>) {
        self.right_drawer = Some(RightDrawer::ChatInfo(chat_jid.clone()));
        self.ensure_chat_media_index(&chat_jid, cx);
        self.prefetch_chat_media(&chat_jid, 8, cx);
        cx.notify();
    }

    pub fn open_chat_media(&mut self, chat_jid: String, tab: ChatMediaTab, cx: &mut Context<Self>) {
        self.right_drawer = Some(RightDrawer::ChatMedia {
            chat_jid: chat_jid.clone(),
            tab,
        });
        self.ensure_chat_media_index(&chat_jid, cx);
        if tab == ChatMediaTab::Media {
            self.hydrate_dto_thumbnails(&chat_jid, cx);
        }
        cx.notify();
    }

    /// Paginate ALL stored messages for `chat_jid` from `whatsapp.db` via `Req::ListMessages`
    /// using `next_cursor` so Contact Info & Media drawer show the full chat media count
    /// and items (not just the latest ~25 messages in RAM).
    fn ensure_chat_media_index(&mut self, chat_jid: &str, cx: &mut Context<Self>) {
        if self
            .chat_media_index
            .get(chat_jid)
            .is_some_and(|idx| idx.loading || idx.loaded)
        {
            return;
        }
        let Some(account) = self.client.as_ref().map(|c| c.account().get()) else {
            return;
        };
        let entry = self
            .chat_media_index
            .entry(chat_jid.to_string())
            .or_default();
        entry.loading = true;

        let generation = self.document_state_generation;
        let jid = chat_jid.to_string();
        let req_jid = jid.clone();

        // Decode thumbnails for any deferred-cache images already in `chat.messages`.
        self.decode_chat_media_thumbnails(chat_jid, cx);

        let job = cx.background_spawn(async move {
            let mut collected = Vec::new();
            let mut cursor: Option<String> = None;
            // Paginate through local SQLite (fast local IPC, ~2ms/page, up to 120 pages = ~6,000 msgs).
            for _ in 0..120 {
                let reply = super::desktop::execute(
                    account,
                    Req::ListMessages {
                        chat_jid: req_jid.clone(),
                        limit: 200,
                        before: cursor.clone(),
                        after: None,
                    },
                    None,
                );
                let Ok(rwhatsapp_ipc::wire::response::DaemonResponse::Messages {
                    messages,
                    next_cursor,
                }) = reply
                else {
                    break;
                };
                if messages.is_empty() {
                    break;
                }
                for m in messages {
                    let is_media = matches!(
                        m.kind.as_str(),
                        "image" | "video" | "document" | "ptv" | "album"
                    );
                    let is_link = m
                        .text
                        .as_deref()
                        .is_some_and(|t| t.contains("http://") || t.contains("https://"));
                    if is_media || is_link {
                        collected.push(m);
                    }
                }
                match next_cursor {
                    Some(next) if Some(&next.0) != cursor.as_ref() => cursor = Some(next.0),
                    _ => break,
                }
            }
            collected
        });
        cx.spawn(async move |app, cx| {
            let messages = job.await;
            let _ = app.update(cx, |app, cx| {
                if app.document_state_generation != generation {
                    return;
                }
                let idx = app.chat_media_index.entry(jid.clone()).or_default();
                idx.loading = false;
                idx.messages = messages;
                idx.loaded = true;
                app.decode_chat_media_thumbnails(&jid, cx);
                app.hydrate_dto_thumbnails(&jid, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn media_drawer_is_open(&self, chat_jid: &str) -> bool {
        matches!(&self.right_drawer,
            Some(RightDrawer::ChatMedia { chat_jid: jid, tab: ChatMediaTab::Media }) if jid == chat_jid)
    }

    /// Download & decode thumbnails for older image AND video messages in `chat_media_index`
    /// in parallel batches of 6, caching tiny 240x240 JPEGs on disk so repeat opens are instant.
    fn hydrate_dto_thumbnails(&mut self, chat_jid: &str, cx: &mut Context<Self>) {
        if !self.media_drawer_is_open(chat_jid) {
            return;
        }
        let Some(account) = self.client.as_ref().map(|c| c.account().get()) else {
            return;
        };
        let Some(idx) = self.chat_media_index.get_mut(chat_jid) else {
            return;
        };
        if idx.hydrating_thumbs {
            return;
        }
        let to_fetch: Vec<(String, String)> = idx
            .messages
            .iter()
            .take(CHAT_MEDIA_DRAWER_LIMIT)
            .filter(|m| {
                matches!(m.kind.as_str(), "image" | "video") && !idx.thumbnails.contains_key(&m.id)
            })
            .map(|m| (m.id.clone(), m.kind.clone()))
            .collect();
        if to_fetch.is_empty() {
            return;
        }
        idx.hydrating_thumbs = true;
        let jid = chat_jid.to_string();
        let generation = self.document_state_generation;

        cx.spawn(async move |app, cx| {
            for batch in to_fetch.chunks(6) {
                if !app
                    .update(cx, |app, _| {
                        app.document_state_generation == generation
                            && app.media_drawer_is_open(&jid)
                    })
                    .unwrap_or(false)
                {
                    break;
                }
                let mut tasks = Vec::with_capacity(batch.len());
                for (msg_id, kind) in batch {
                    let req_jid = jid.clone();
                    let req_id = msg_id.clone();
                    let req_kind = kind.clone();
                    tasks.push(cx.background_spawn(async move {
                        let thumb_file = safe_thumb_path(&req_id);
                        // Fast path: disk thumbnail cache (<2ms!)
                        if let Some(ref tf) = thumb_file
                            && tf.is_file()
                            && let Ok(bytes) = std::fs::read(tf)
                            && let Some(render) = decode_render_thumb(&bytes)
                        {
                            return (req_id, None, Some(render));
                        }

                        if let Ok(rwhatsapp_ipc::wire::response::DaemonResponse::MediaDownloaded {
                            local_path,
                            ..
                        }) = super::desktop::execute(
                            account,
                            Req::DownloadMedia {
                                chat_jid: req_jid.clone(),
                                message_id: req_id.clone(),
                                destination: None,
                                preview_only: true,
                                refresh_expired: false,
                            },
                            None,
                        ) && let Ok(bytes) = std::fs::read(&local_path)
                            && let Some(render) = decode_render_thumb(&bytes)
                        {
                            return (req_id, None, Some(render));
                        }

                        let reply = super::desktop::execute(
                            account,
                            Req::DownloadMedia {
                                refresh_expired: false,
                                preview_only: false,
                                chat_jid: req_jid,
                                message_id: req_id.clone(),
                                destination: None,
                            },
                            None,
                        );
                        let Ok(rwhatsapp_ipc::wire::response::DaemonResponse::MediaDownloaded {
                            local_path,
                            ..
                        }) = reply
                        else {
                            return (req_id, None, None);
                        };
                        let path = PathBuf::from(&local_path);
                        let maybe_render = if req_kind == "video" {
                            if let Some(ref tf) = thumb_file
                                && extract_video_first_frame(&path, tf)
                                && let Ok(bytes) = std::fs::read(tf)
                            {
                                decode_render_thumb(&bytes)
                            } else {
                                None
                            }
                        } else if let Ok(bytes) = std::fs::read(&path)
                            && !bytes.is_empty()
                            && bytes.len() <= 20 * 1024 * 1024
                        {
                            if let Some(ref tf) = thumb_file {
                                if let Some(parent) = tf.parent() {
                                    let _ = std::fs::create_dir_all(parent);
                                }
                                if let Ok(mut reader) =
                                    image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
                                        .with_guessed_format()
                                {
                                    reader.no_limits();
                                    if let Ok(decoded) = reader.decode() {
                                        let _ = decoded
                                            .thumbnail(240, 240)
                                            .to_rgb8()
                                            .save_with_format(tf, image::ImageFormat::Jpeg);
                                    }
                                }
                            }
                            decode_render_thumb(&bytes)
                        } else {
                            None
                        };
                        (req_id, Some(path), maybe_render)
                    }));
                }

                let mut results = Vec::with_capacity(tasks.len());
                for task in tasks {
                    results.push(task.await);
                }

                let keep_going = app
                    .update(cx, |app, cx| {
                        if app.document_state_generation != generation {
                            return false;
                        }
                        let idx = app.chat_media_index.entry(jid.clone()).or_default();
                        let mut changed = false;
                        for (msg_id, maybe_path, maybe_img) in results {
                            if let Some(path) = maybe_path {
                                idx.local_paths.insert(msg_id.clone(), path);
                            }
                            if let Some(img) = maybe_img {
                                idx.thumbnails.insert(msg_id, img);
                                changed = true;
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
            let _ = app.update(cx, |app, _| {
                if app.document_state_generation != generation {
                    return;
                }
                if let Some(idx) = app.chat_media_index.get_mut(&jid) {
                    idx.hydrating_thumbs = false;
                }
            });
        })
        .detach();
    }

    /// Open ANY photo or video from the Media drawer inside RWhatsapp's own fullscreen
    /// MediaViewer & built-in video player (never launching an external app).
    pub(super) fn open_gallery_video(
        &mut self,
        jid: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(message) = self
            .chat_named(jid)
            .and_then(|chat| chat.messages.iter().find(|message| message.id == id))
        else {
            return false;
        };
        let Some(media) = message
            .media
            .as_ref()
            .filter(|media| media.media_type == MediaType::Video)
        else {
            return false;
        };
        let dto = rwhatsapp_ipc::wire::dto::MessageDto {
            id: id.into(),
            chat_jid: jid.into(),
            sender_jid: message.sender.clone(),
            from_me: message.is_from_me,
            timestamp_ms: message.timestamp.timestamp_millis(),
            text: media.caption.clone(),
            kind: "video".into(),
            media: Some(rwhatsapp_ipc::wire::dto::MediaDto {
                mime_type: media.mime_type.clone(),
                filename: media.file_name.clone(),
                ..Default::default()
            }),
            ..Default::default()
        };
        self.open_drawer_media_item(jid.into(), dto, window, cx);
        true
    }

    pub fn open_drawer_media_item(
        &mut self,
        chat_jid: String,
        dto: rwhatsapp_ipc::wire::dto::MessageDto,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(chat) = self.chat_named(&chat_jid)
            && let Some(media) = chat
                .messages
                .iter()
                .find(|m| m.id == dto.id)
                .and_then(|m| m.media.as_ref())
            && !media.data.is_empty()
            && !media.data_is_preview
            && let Some(viewer) =
                super::MediaViewer::open(chat_jid.clone(), &dto.id, &chat.messages)
        {
            let video = (media.media_type == MediaType::Video).then(|| media.data.clone());
            self.viewer.update(cx, |state, cx| state.open(viewer, cx));
            self.stop_user_media();
            if let Some(data) = video {
                self.play_drawer_video(dto.id, data, cx);
            }
            cx.notify();
            return;
        }

        let Some(account) = self.client.as_ref().map(|c| c.account().get()) else {
            return;
        };
        let cached_path = self
            .chat_media_index
            .get(&chat_jid)
            .and_then(|i| i.local_paths.get(&dto.id).cloned());
        let generation = self.document_state_generation;
        let req_jid = chat_jid.clone();
        let req_id = dto.id.clone();

        let job = cx.background_spawn(async move {
            let path = if let Some(p) = cached_path
                && p.is_file()
            {
                p
            } else {
                let reply = super::desktop::execute(
                    account,
                    Req::DownloadMedia {
                        refresh_expired: true,
                        preview_only: false,
                        chat_jid: req_jid,
                        message_id: req_id,
                        destination: None,
                    },
                    None,
                );
                let rwhatsapp_ipc::wire::response::DaemonResponse::MediaDownloaded {
                    local_path,
                    ..
                } = reply?
                else {
                    return Err("No media returned".to_string());
                };
                PathBuf::from(local_path)
            };
            let bytes = std::fs::read(&path).map_err(|err| err.to_string())?;
            if bytes.is_empty() {
                return Err("Downloaded file is empty".to_string());
            }
            Ok((path, bytes))
        });

        cx.spawn(async move |app, cx| {
            let result = job.await;
            let _ = app.update(cx, |app, cx| {
                if app.document_state_generation != generation {
                    return;
                }
                let (path, bytes) = match result {
                    Ok(media) => media,
                    Err(error) => {
                        app.notify_user(
                            format!("Could not open media. {error}"),
                            super::notices::Tone::Problem,
                            cx,
                        );
                        return;
                    }
                };
                if let Some(idx) = app.chat_media_index.get_mut(&chat_jid) {
                    idx.local_paths.insert(dto.id.clone(), path);
                }
                let media_type = if dto.kind == "video" {
                    MediaType::Video
                } else {
                    MediaType::Image
                };
                let mime_type = dto
                    .media
                    .as_ref()
                    .map(|m| m.mime_type.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if media_type == MediaType::Video {
                            "video/mp4".to_string()
                        } else {
                            "image/jpeg".to_string()
                        }
                    });
                let mut msg = ChatMessage::new_incoming(
                    dto.id.clone(),
                    dto.sender_jid.clone(),
                    dto.text.clone().unwrap_or_default(),
                );
                msg.is_from_me = dto.from_me;
                if let Some(ts) = chrono::DateTime::from_timestamp_millis(dto.timestamp_ms) {
                    msg.timestamp = ts;
                }
                msg.media = Some(rwhatsapp_core::MediaContent {
                    media_type,
                    mime_type,
                    data: Arc::new(bytes),
                    data_is_preview: false,
                    data_is_server_preview: false,
                    cache_key: None,
                    preview_cache_key: None,
                    caption: dto.text.clone(),
                    file_name: dto.media.as_ref().and_then(|m| m.filename.clone()),
                    duration_secs: None,
                    waveform: None,
                    width: None,
                    height: None,
                    downloadable: None,
                    preview_downloadable: None,
                    is_animated: false,
                    is_video_note: false,
                    is_view_once: false,
                });
                let msg_id = msg.id.clone();
                let video_data =
                    (dto.kind == "video").then(|| msg.media.as_ref().unwrap().data.clone());
                if app
                    .chat_named(&chat_jid)
                    .is_some_and(|chat| chat.messages.iter().any(|m| m.id == msg_id))
                {
                    app.update_chat_media_data(
                        Some(&chat_jid),
                        &msg_id,
                        msg.media.as_ref().unwrap().data.clone(),
                        false,
                        cx,
                    );
                } else {
                    app.add_message_to_chat(&chat_jid, msg, cx);
                }
                if let Some(chat) = app.find_chat(&chat_jid)
                    && let Some(viewer) =
                        super::MediaViewer::open(chat_jid.clone(), &msg_id, &chat.messages)
                {
                    app.viewer.update(cx, |state, cx| state.open(viewer, cx));
                    app.stop_user_media();
                    if let Some(data) = video_data {
                        app.play_drawer_video(msg_id, data, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn decode_chat_media_thumbnails(&mut self, chat_jid: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_named(chat_jid) else {
            return;
        };
        let cache = self.media_cache();
        let existing = self
            .chat_media_index
            .get(chat_jid)
            .map(|i| i.thumbnails.keys().cloned().collect::<HashSet<_>>())
            .unwrap_or_default();
        let inputs: Vec<_> = chat
            .messages
            .iter()
            .rev()
            .filter_map(|m| {
                if existing.contains(&m.id) {
                    return None;
                }
                let media = m.media.as_ref()?;
                if !matches!(media.media_type, MediaType::Image | MediaType::Video) {
                    return None;
                }
                Some((
                    m.id.clone(),
                    media.data.clone(),
                    media.preview_cache_key.clone(),
                    media.cache_key.clone(),
                ))
            })
            .take(48)
            .collect();
        if inputs.is_empty() {
            return;
        }
        let jid = chat_jid.to_string();
        let generation = self.document_state_generation;
        cx.spawn(async move |app, cx| {
            for batch in inputs.chunks(8) {
                let batch = batch.to_vec();
                let cache = cache.clone();
                let decoded = cx
                    .background_spawn(async move {
                        let mut out = Vec::new();
                        for (id, mut bytes, preview, original) in batch {
                            if bytes.is_empty() {
                                let Some(cache) = cache.as_ref() else {
                                    continue;
                                };
                                let Some(found) =
                                    preview.iter().chain(original.iter()).find_map(|k| {
                                        if cache.defers_message_media() {
                                            cache.read_deferred(k, 4 * 1024 * 1024).ok()
                                        } else {
                                            cache
                                                .read(k)
                                                .ok()
                                                .filter(|b| b.len() <= 4 * 1024 * 1024)
                                        }
                                    })
                                else {
                                    continue;
                                };
                                bytes = found;
                            }
                            if bytes.len() > 6 * 1024 * 1024 {
                                continue;
                            }
                            let Ok(mut reader) =
                                image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
                                    .with_guessed_format()
                            else {
                                continue;
                            };
                            reader.no_limits();
                            let Ok(img) = reader.decode() else {
                                continue;
                            };
                            let thumb = img.thumbnail(240, 240).to_rgba8();
                            let mut bgra = thumb.into_raw();
                            for px in bgra.chunks_exact_mut(4) {
                                px.swap(0, 2);
                            }
                            let (w, h) = {
                                let t = img.thumbnail(240, 240);
                                (t.width(), t.height())
                            };
                            if let Some(buf) = image::RgbaImage::from_raw(w, h, bgra) {
                                let frame = image::Frame::new(buf);
                                out.push((id, Arc::new(gpui::RenderImage::new(vec![frame]))));
                            }
                        }
                        out
                    })
                    .await;
                if decoded.is_empty() {
                    continue;
                }
                let ok = app
                    .update(cx, |app, cx| {
                        if app.document_state_generation != generation {
                            return false;
                        }
                        let idx = app.chat_media_index.entry(jid.clone()).or_default();
                        for (id, img) in decoded {
                            idx.thumbnails.insert(id, img);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !ok {
                    break;
                }
            }
        })
        .detach();
    }

    fn prefetch_chat_media(&mut self, chat_jid: &str, max_items: usize, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_named(chat_jid) else {
            return;
        };
        let to_fetch: Vec<String> = chat
            .messages
            .iter()
            .rev()
            .filter(|m| {
                m.media.as_ref().is_some_and(|media| {
                    (media.data.is_empty() || media.data_is_preview)
                        && super::preview_source(chat_jid, media).is_some()
                })
            })
            .take(max_items)
            .map(|m| m.id.clone())
            .collect();
        for msg_id in to_fetch {
            self.improve_channel_preview(chat_jid.to_string(), msg_id, cx);
        }
    }

    pub fn open_message_info(
        &mut self,
        chat_jid: String,
        message_id: String,
        cx: &mut Context<Self>,
    ) {
        self.right_drawer = Some(RightDrawer::MessageInfo {
            chat_jid: chat_jid.clone(),
            message_id: message_id.clone(),
        });
        if let Some(client) = self.client.as_ref() {
            let rx = client.message_receipts(&chat_jid, &message_id);
            self.message_receipts_loading = Some((chat_jid.clone(), message_id.clone()));
            self.message_receipts = None;
            cx.spawn(async move |this, cx| {
                let result = match rx.await {
                    Ok(Ok(report)) => Ok(report),
                    Ok(Err(err)) => Err(err.detail),
                    Err(_) => Err("request cancelled".to_string()),
                };
                let _ = this.update(cx, |app, cx| {
                    if app.message_receipts_loading.as_ref().map(|(c, m)| (c.as_str(), m.as_str()))
                        == Some((chat_jid.as_str(), message_id.as_str()))
                    {
                        app.message_receipts_loading = None;
                        app.message_receipts = Some((chat_jid, message_id, result));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub fn open_starred_messages(&mut self, cx: &mut Context<Self>) {
        self.right_drawer = Some(RightDrawer::StarredMessages);
        cx.notify();
    }

    pub fn open_reactions_drawer(
        &mut self,
        chat_jid: String,
        message_id: String,
        filter_emoji: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.right_drawer = Some(RightDrawer::Reactions {
            chat_jid,
            message_id,
            filter_emoji,
        });
        cx.notify();
    }

    pub fn close_right_drawer(&mut self, cx: &mut Context<Self>) {
        if self.right_drawer.take().is_some() {
            cx.notify();
        }
    }

    pub fn is_message_starred(&self, chat_jid: &str, message_id: &str) -> bool {
        self.starred_messages.contains(chat_jid, message_id)
    }

    pub fn toggle_star_message(
        &mut self,
        chat_jid: String,
        message_id: String,
        cx: &mut Context<Self>,
    ) {
        let now_starred = self.starred_messages.toggle(chat_jid.clone(), message_id);
        self.invalidate_message_cache(&chat_jid, cx);
        self.notify_user(
            if now_starred {
                "Message starred"
            } else {
                "Message unstarred"
            },
            crate::app::notices::Tone::Info,
            cx,
        );
        cx.notify();
    }

    pub fn archived_chat_count(&self) -> usize {
        self.chats.iter().filter(|c| c.archived).count()
    }

    pub fn export_chat_transcript(&mut self, chat_jid: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_named(chat_jid).cloned() else {
            return;
        };
        let safe_name: String = chat
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .take(40)
            .collect();
        let filename = format!(
            "RWhatsapp-{}.txt",
            if safe_name.trim().is_empty() {
                "chat"
            } else {
                safe_name.trim()
            }
        );
        let dir = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|h| PathBuf::from(h).join("Downloads"))
            .unwrap_or_else(std::env::temp_dir);
        let path = dir.join(&filename);

        let mut lines = Vec::with_capacity(chat.messages.len());
        for msg in &chat.messages {
            let ts = msg
                .timestamp
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M");
            let author = if msg.is_from_me {
                "You".to_string()
            } else {
                msg.author_label().into_owned()
            };
            let text = message_preview_text(msg);
            lines.push(format!("[{ts}] {author}: {text}"));
        }
        let body = lines.join("\r\n");
        match std::fs::write(&path, body) {
            Ok(()) => self.notify_user(
                format!("Exported {} messages to {}", lines.len(), path.display()),
                crate::app::notices::Tone::Info,
                cx,
            ),
            Err(err) => self.notify_user(
                format!("Failed to export chat: {err}"),
                crate::app::notices::Tone::Problem,
                cx,
            ),
        }
    }

    /// Render the active right-side drawer (Contact/Group Info, Message Info, or Starred Messages).
    pub fn render_right_drawer(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let drawer = self.right_drawer.as_ref()?;
        let body = match drawer {
            RightDrawer::ChatInfo(jid) => self.render_chat_info_drawer(jid, cx),
            RightDrawer::ChatMedia { chat_jid, tab } => {
                self.render_chat_media_drawer(chat_jid, *tab, cx)
            }
            RightDrawer::MessageInfo {
                chat_jid,
                message_id,
            } => self.render_message_info_drawer(chat_jid, message_id, cx),
            RightDrawer::Reactions {
                chat_jid,
                message_id,
                filter_emoji,
            } => self.render_reactions_drawer(chat_jid, message_id, filter_emoji.as_deref(), cx),
            #[cfg(windows)]
            RightDrawer::Transcript { text, ready, .. } => {
                let copy = text.clone();
                div()
                    .flex().flex_col().size_full()
                    .child(self.drawer_header(super::extras::transcript_label(), false, cx))
                    .child(div().id("voice-transcript").flex_1().overflow_y_scroll()
                        .p_4().child(text.clone()))
                    .when(*ready, |el| el.child(Button::new("copy-transcript")
                        .label(crate::tr!(CopyText))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        })))
                    .into_any_element()
            }
            RightDrawer::StarredMessages => self.render_starred_drawer(cx),
        };
        Some(
            div()
                .w(px(410.0))
                .flex_shrink_0()
                .h_full()
                .flex()
                .flex_col()
                .bg(cx.theme().sidebar)
                .border_l_1()
                .border_color(cx.theme().border)
                .child(body)
                .into_any_element(),
        )
    }

    fn drawer_header(
        &self,
        title: &'static str,
        show_edit: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let close_entity = cx.entity();
        let is_dark = cx.product().palette.is_dark();
        let close_bg = if is_dark {
            Hsla::from(rgb(WA_PILL_BG_DARK))
        } else {
            cx.theme().secondary
        };
        let close_hover = if is_dark {
            Hsla::from(rgb(WA_PILL_HOVER_DARK))
        } else {
            cx.theme().list_hover
        };

        div()
            .h(px(60.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .id("close-right-drawer")
                            .size(px(36.0))
                            .rounded_full()
                            .hover(move |s| s.bg(close_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(move |_, _window, cx| {
                                close_entity.update(cx, |app, cx| app.close_right_drawer(cx));
                            })
                            .child(
                                Icon::new(IconName::Close)
                                    .size(px(16.0))
                                    .text_color(cx.theme().foreground),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(title),
                    ),
            )
            .when(show_edit, |el| {
                el.child(
                    div()
                        .size(px(36.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(ProductIcon::WaCiEdit)
                                .size(px(20.0))
                                .text_color(cx.theme().foreground.opacity(0.85)),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_chat_info_drawer(&self, chat_jid: &str, cx: &Context<Self>) -> AnyElement {
        let Some(chat) = self.chat_named(chat_jid) else {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(self.drawer_header("Contact info", false, cx))
                .child(
                    div()
                        .p(px(24.0))
                        .text_color(cx.theme().muted_foreground)
                        .child("Conversation unavailable"),
                )
                .into_any_element();
        };

        let entity = cx.entity();
        let is_group = chat.is_group;
        let is_dark = cx.product().palette.is_dark();
        let title = if is_group {
            "Group info"
        } else {
            "Contact info"
        };
        let phone = formatted_phone_from_jid(&chat.jid);
        let roster = self.group_members(&chat.jid);
        let is_archived = chat.archived;
        let is_muted = chat
            .muted_until
            .is_some_and(|t| t > rwhatsapp_core::time::now_utc());
        let is_favorite = self.is_chat_favorite(&chat.jid);
        let starred_in_chat = self.starred_messages.count_in(&chat.jid);

        // Count ALL media/links/docs from the full SQLite index (falling back to loaded chat.messages)
        // and collect up to 4 real photo thumbnails (including deferred-cache thumbnails!).
        let index = self.chat_media_index.get(&chat.jid);
        let ram_media_count = chat
            .messages
            .iter()
            .filter(|m| m.media.is_some() || m.content.contains("http"))
            .count();
        let db_media_count = index.map(|i| i.messages.len()).unwrap_or(0);
        let media_count = ram_media_count.max(db_media_count);

        let mut thumb_sources: Vec<gpui::ImageSource> = Vec::new();
        let mut thumb_seen = HashSet::new();
        for msg in chat.messages.iter().rev() {
            if thumb_sources.len() >= 4 {
                break;
            }
            if let Some(media) = &msg.media
                && matches!(media.media_type, MediaType::Image | MediaType::Video)
            {
                if let Some(render_img) = index.and_then(|i| i.thumbnails.get(&msg.id)) {
                    thumb_seen.insert(msg.id.clone());
                    thumb_sources.push(gpui::ImageSource::Render(render_img.clone()));
                } else if !media.data.is_empty()
                    && let Some(retained) = self.get_decoded_image(&msg.id, media, cx)
                {
                    thumb_seen.insert(msg.id.clone());
                    thumb_sources.push(retained.source(false));
                }
            }
        }
        if thumb_sources.len() < 4
            && let Some(idx) = index
        {
            for dto in &idx.messages {
                if thumb_sources.len() >= 4 {
                    break;
                }
                if !thumb_seen.contains(&dto.id)
                    && let Some(render_img) = idx.thumbnails.get(&dto.id)
                {
                    thumb_seen.insert(dto.id.clone());
                    thumb_sources.push(gpui::ImageSource::Render(render_img.clone()));
                }
            }
        }

        // Find groups in common (for 1:1 contacts)
        let peer_user = chat.jid.split('@').next().unwrap_or("");
        let common_groups: Vec<&rwhatsapp_core::Chat> = if !is_group && !peer_user.is_empty() {
            self.chats
                .iter()
                .map(|c| c.as_ref())
                .filter(|c| {
                    c.is_group
                        && (c.participants.contains_key(&chat.jid)
                            || c.participants
                                .keys()
                                .any(|k| k.split('@').next() == Some(peer_user)))
                })
                .collect()
        } else {
            Vec::new()
        };

        let callable = !is_group && self.can_send();
        let jid_owned = chat.jid.clone();
        let display_name = chat.name.clone();
        let divider_color = cx.theme().border.opacity(0.65);
        let pill_bg = if is_dark {
            Hsla::from(rgb(WA_PILL_BG_DARK))
        } else {
            cx.theme().secondary
        };
        let pill_hover = if is_dark {
            Hsla::from(rgb(WA_PILL_HOVER_DARK))
        } else {
            cx.theme().list_hover
        };
        let danger_coral = Hsla::from(rgb(WA_DANGER_CORAL));
        let hover_row = cx.theme().list_hover;

        // Official WhatsApp Desktop 56x44 dark pill action button with label underneath
        let pill_action =
            |id: &'static str,
             icon: ProductIcon,
             label: &'static str,
             enabled: bool,
             on_click: Box<dyn Fn(&mut Window, &mut App) + 'static>| {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id(id)
                            .w(px(58.0))
                            .h(px(44.0))
                            .rounded_full()
                            .bg(pill_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(enabled, move |el| {
                                el.cursor_pointer()
                                    .hover(move |s| s.bg(pill_hover))
                                    .on_click(move |_, window, cx| on_click(window, cx))
                            })
                            .when(!enabled, |el| el.opacity(0.45))
                            .child(
                                Icon::new(icon)
                                    .size(px(20.0))
                                    .text_color(cx.theme().foreground),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(cx.theme().foreground.opacity(0.9))
                            .child(label),
                    )
            };

        // Official WhatsApp Contact Info row (20px WDS icon, 20px gap, 15px label, optional subtitle / right count)
        let info_row =
            |id: &'static str,
             icon: ProductIcon,
             label: String,
             subtitle: Option<String>,
             right_text: Option<String>,
             is_danger: bool,
             on_click: Box<dyn Fn(&mut Window, &mut App) + 'static>| {
                let icon_fg = if is_danger {
                    danger_coral
                } else {
                    cx.theme().muted_foreground
                };
                let text_fg = if is_danger {
                    danger_coral
                } else {
                    cx.theme().foreground
                };
                div()
                    .id(id)
                    .mx(px(8.0))
                    .px(px(14.0))
                    .py(px(13.0))
                    .rounded(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(20.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_row))
                    .on_click(move |_, window, cx| on_click(window, cx))
                    .child(
                        Icon::new(icon)
                            .size(px(20.0))
                            .flex_shrink_0()
                            .text_color(icon_fg),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .text_color(text_fg)
                                    .child(crate::emoji::styled(label)),
                            )
                            .when_some(subtitle, |el, sub| {
                                el.child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(sub),
                                )
                            }),
                    )
                    .when_some(right_text, |el, rt| {
                        el.child(
                            div()
                                .text_size(px(14.0))
                                .text_color(cx.theme().muted_foreground)
                                .child(rt),
                        )
                    })
            };

        let voice_entity = entity.clone();
        let voice_jid = jid_owned.clone();
        let video_entity = entity.clone();
        let video_jid = jid_owned.clone();
        let search_entity = entity.clone();
        let gallery_jid = jid_owned.clone();
        let gallery_thumb_jid = jid_owned.clone();
        let gallery_entity = entity.clone();
        let gallery_thumb_entity = entity.clone();
        let starred_entity = entity.clone();
        let mute_entity = entity.clone();
        let mute_jid = jid_owned.clone();
        let theme_entity = entity.clone();
        let fav_entity = entity.clone();
        let fav_jid = jid_owned.clone();
        let list_entity = entity.clone();
        let list_jid = jid_owned.clone();
        let export_entity = entity.clone();
        let export_jid = jid_owned.clone();
        let clear_entity = entity.clone();
        let block_entity = entity.clone();
        let report_entity = entity.clone();
        let delete_entity = entity.clone();
        let delete_jid = jid_owned.clone();
        let block_name = display_name.clone();
        let report_name = display_name.clone();

        let mut content = div()
            .id("chat-info-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .pb(px(24.0))
            // 1. Identity block (120px avatar + 22px name + formatted phone + 3 pill actions)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(px(24.0))
                    .pt(px(12.0))
                    .pb(px(22.0))
                    .child(
                        Avatar::new(chat.jid.clone(), &chat.name, px(120.0))
                            .group(is_group)
                            .picture(chat.avatar_cache_key.clone(), self.media_cache())
                            .on(cx.theme().sidebar),
                    )
                    .child(
                        div()
                            .mt(px(14.0))
                            .text_size(px(22.0))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_color(cx.theme().foreground)
                            .text_center()
                            .child(crate::emoji::styled(chat.name.clone())),
                    )
                    .when_some(phone.clone(), |el, num| {
                        let copy_num = num.clone();
                        el.child(
                            div()
                                .id("copy-contact-phone")
                                .mt(px(4.0))
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_row))
                                .on_click(move |_, _window, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copy_num.clone(),
                                    ));
                                })
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(num),
                                ),
                        )
                    })
                    .when(is_group, |el| {
                        let count = roster.map(|r| r.size()).unwrap_or(0);
                        el.child(
                            div()
                                .mt(px(4.0))
                                .text_size(px(14.0))
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("Group · {count} members")),
                        )
                    })
                    // Official 3 circular/pill action buttons: Voice, Video, Search
                    .child(
                        div()
                            .mt(px(18.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(16.0))
                            .when(!is_group, |row| {
                                row.child(pill_action(
                                    "info-voice-call",
                                    ProductIcon::Phone,
                                    "Voice",
                                    callable,
                                    Box::new(move |_, cx| {
                                        voice_entity.update(cx, |app, cx| {
                                            app.start_call(voice_jid.clone(), false, cx);
                                        });
                                    }),
                                ))
                                .child(pill_action(
                                    "info-video-call",
                                    ProductIcon::Video,
                                    "Video",
                                    callable,
                                    Box::new(move |_, cx| {
                                        video_entity.update(cx, |app, cx| {
                                            app.start_call(video_jid.clone(), true, cx);
                                        });
                                    }),
                                ))
                            })
                            .child(pill_action(
                                "info-search-chat",
                                ProductIcon::Search,
                                "Search",
                                true,
                                Box::new(move |window, cx| {
                                    search_entity.update(cx, |app, cx| {
                                        app.toggle_conversation_search(window, cx);
                                    });
                                }),
                            )),
                    ),
            )
            // 2. Media, links and docs + 4 real photo thumbnails
            .child(div().mx(px(18.0)).h(px(1.0)).bg(divider_color))
            .child(
                div()
                    .py(px(10.0))
                    .flex()
                    .flex_col()
                    .child(info_row(
                        "info-media-gallery",
                        ProductIcon::Gallery,
                        "Media, links and docs".to_string(),
                        None,
                        Some(format_thousands(media_count)),
                        false,
                        Box::new(move |_, cx| {
                            gallery_entity.update(cx, |app, cx| {
                                app.open_chat_media(gallery_jid.clone(), ChatMediaTab::Media, cx);
                            });
                        }),
                    ))
                    .when(!thumb_sources.is_empty(), |el| {
                        el.child(
                            div()
                                .id("info-media-thumbs")
                                .px(px(20.0))
                                .pt(px(6.0))
                                .pb(px(10.0))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(move |_, _window, cx| {
                                    gallery_thumb_entity.update(cx, |app, cx| {
                                        app.open_chat_media(
                                            gallery_thumb_jid.clone(),
                                            ChatMediaTab::Media,
                                            cx,
                                        );
                                    });
                                })
                                .children(thumb_sources.into_iter().map(|source| {
                                    div()
                                        .size(px(86.0))
                                        .rounded(px(8.0))
                                        .overflow_hidden()
                                        .bg(pill_bg)
                                        .child(img(source).size_full().object_fit(ObjectFit::Cover))
                                })),
                        )
                    }),
            )
            .child(div().mx(px(18.0)).h(px(1.0)).bg(divider_color))
            // 3. Official Settings Rows (Starred, Notifications, Disappearing, Restricted, Chat theme, Encryption)
            .child(
                div()
                    .py(px(8.0))
                    .flex()
                    .flex_col()
                    .child(info_row(
                        "info-starred",
                        ProductIcon::WaCiStar,
                        "Starred messages".to_string(),
                        None,
                        Some(starred_in_chat.to_string()),
                        false,
                        Box::new(move |_, cx| {
                            starred_entity.update(cx, |app, cx| app.open_starred_messages(cx));
                        }),
                    ))
                    .child(info_row(
                        "info-mute",
                        ProductIcon::WaCiBell,
                        "Notification settings".to_string(),
                        is_muted.then(|| "Muted".to_string()),
                        None,
                        false,
                        Box::new(move |_, cx| {
                            mute_entity.update(cx, |app, cx| {
                                app.chat_command(
                                    Req::MuteChat {
                                        chat_jid: mute_jid.clone(),
                                        mute_duration_seconds: is_muted.then_some(0),
                                    },
                                    cx,
                                );
                            });
                        }),
                    ))
                    .child(info_row(
                        "info-disappearing",
                        ProductIcon::WaCiTimer,
                        "Disappearing messages".to_string(),
                        Some("Off".to_string()),
                        None,
                        false,
                        Box::new(|_, _| {}),
                    ))
                    .child(info_row(
                        "info-restricted",
                        ProductIcon::WaCiShield,
                        "Restricted chat".to_string(),
                        Some("Off".to_string()),
                        None,
                        false,
                        Box::new(|_, _| {}),
                    ))
                    .child(info_row(
                        "info-theme",
                        ProductIcon::WaCiPalette,
                        "Chat theme".to_string(),
                        None,
                        None,
                        false,
                        Box::new(move |window, cx| {
                            theme_entity.update(cx, |app, cx| app.open_settings(window, cx));
                        }),
                    ))
                    .child(info_row(
                        "info-encryption",
                        ProductIcon::Lock,
                        "Encryption".to_string(),
                        Some("Messages are end-to-end encrypted. Click to verify.".to_string()),
                        None,
                        false,
                        Box::new(|_, _| {}),
                    )),
            )
            .child(div().mx(px(18.0)).h(px(1.0)).bg(divider_color));

        // 4. Groups in common (for 1:1 contacts) OR Group members (for groups)
        if !is_group && !common_groups.is_empty() {
            let mut groups_box = div().py(px(12.0)).flex().flex_col().child(
                div()
                    .px(px(22.0))
                    .pb(px(10.0))
                    .text_size(px(13.5))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} {} in common",
                        common_groups.len(),
                        if common_groups.len() == 1 {
                            "group"
                        } else {
                            "groups"
                        }
                    )),
            );
            for (idx, group) in common_groups.iter().take(10).enumerate() {
                let open_entity = entity.clone();
                let open_jid = group.jid.clone();
                let mut member_names: Vec<&str> = group
                    .participants
                    .values()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .take(8)
                    .collect();
                member_names.sort_unstable();
                let members_preview = member_names.join(", ");
                let name_rtl = text_direction::is_rtl(&group.name);
                groups_box = groups_box.child(
                    div()
                        .id(("common-group", idx))
                        .mx(px(8.0))
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(10.0))
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_row))
                        .on_click(move |_, window, cx| {
                            open_entity.update(cx, |app, cx| {
                                app.select_chat(open_jid.clone(), ChatOpen::ToCompose, window, cx);
                            });
                        })
                        .child(
                            Avatar::new(group.jid.clone(), &group.name, px(44.0))
                                .group(true)
                                .picture(group.avatar_cache_key.clone(), self.media_cache())
                                .on(cx.theme().sidebar),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    parts::one_line()
                                        .when(name_rtl, |el| el.text_right())
                                        .text_size(px(15.0))
                                        .text_color(cx.theme().foreground)
                                        .child(crate::emoji::styled(group.name.clone())),
                                )
                                .when(!members_preview.is_empty(), |el| {
                                    el.child(
                                        parts::one_line()
                                            .text_size(px(13.0))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(members_preview),
                                    )
                                }),
                        ),
                );
            }
            if common_groups.len() > 10 {
                groups_box = groups_box.child(
                    div()
                        .px(px(22.0))
                        .pt(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .text_size(px(14.0))
                        .text_color(cx.theme().foreground)
                        .child(
                            Icon::new(IconName::ChevronDown)
                                .size(px(16.0))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(format!("{} more", common_groups.len() - 10)),
                );
            }
            content = content
                .child(groups_box)
                .child(div().mx(px(18.0)).h(px(1.0)).bg(divider_color));
        } else if is_group
            && let Some(roster) = roster
            && !roster.members.is_empty()
        {
            let mut members_box = div().py(px(12.0)).flex().flex_col().child(
                div()
                    .px(px(22.0))
                    .pb(px(8.0))
                    .text_size(px(13.5))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} members", roster.size())),
            );
            for member in roster.members.iter().take(60) {
                let label = if member.is_self {
                    "You".to_string()
                } else {
                    member
                        .name
                        .clone()
                        .unwrap_or_else(|| member.jid.split('@').next().unwrap_or("").to_string())
                };
                members_box = members_box.child(
                    div()
                        .mx(px(8.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            Avatar::new(member.jid.clone(), &label, px(36.0))
                                .on(cx.theme().sidebar),
                        )
                        .child(
                            parts::one_line()
                                .text_size(px(14.5))
                                .text_color(cx.theme().foreground)
                                .child(crate::emoji::styled(label)),
                        ),
                );
            }
            content = content
                .child(members_box)
                .child(div().mx(px(18.0)).h(px(1.0)).bg(divider_color));
        }

        // 5. Bottom Actions Section (1:1 with Screenshot 2: Favorites, Change list, Export, Clear, Block, Report, Delete)
        content = content.child(
            div()
                .py(px(8.0))
                .flex()
                .flex_col()
                .child(info_row(
                    "info-favorite",
                    ProductIcon::WaCiHeart,
                    if is_favorite {
                        "Remove from Favorites".to_string()
                    } else {
                        "Add to Favorites".to_string()
                    },
                    None,
                    None,
                    false,
                    Box::new(move |_, cx| {
                        fav_entity.update(cx, |app, cx| {
                            app.toggle_chat_favorite(&fav_jid, cx);
                        });
                    }),
                ))
                .child(info_row(
                    "info-change-list",
                    ProductIcon::WaCiList,
                    if is_archived {
                        "Unarchive chat".to_string()
                    } else {
                        "Change list".to_string()
                    },
                    None,
                    None,
                    false,
                    Box::new(move |_, cx| {
                        list_entity.update(cx, |app, cx| {
                            app.chat_command(
                                Req::ArchiveChat {
                                    chat_jid: list_jid.clone(),
                                    archive: !is_archived,
                                },
                                cx,
                            );
                        });
                    }),
                ))
                .child(info_row(
                    "info-export",
                    ProductIcon::WaCiDownload,
                    "Export chat".to_string(),
                    None,
                    None,
                    false,
                    Box::new(move |_, cx| {
                        export_entity.update(cx, |app, cx| {
                            app.export_chat_transcript(&export_jid, cx);
                        });
                    }),
                ))
                .child(info_row(
                    "info-clear",
                    ProductIcon::WaCiClear,
                    "Clear chat".to_string(),
                    None,
                    None,
                    true,
                    Box::new(move |_, cx| {
                        clear_entity.update(cx, |app, cx| {
                            app.notify_user(
                                "Use official WhatsApp on your phone to permanently clear chat history.",
                                crate::app::notices::Tone::Info,
                                cx,
                            );
                        });
                    }),
                ))
                .when(!is_group, |el| {
                    el.child(info_row(
                        "info-block",
                        ProductIcon::WaCiBlock,
                        format!("Block {block_name}"),
                        None,
                        None,
                        true,
                        Box::new(move |_, cx| {
                            block_entity.update(cx, |app, cx| {
                                app.notify_user(
                                    "Contact blocking is managed from your primary phone.",
                                    crate::app::notices::Tone::Info,
                                    cx,
                                );
                            });
                        }),
                    ))
                    .child(info_row(
                        "info-report",
                        ProductIcon::WaCiReport,
                        format!("Report {report_name}"),
                        None,
                        None,
                        true,
                        Box::new(move |_, cx| {
                            report_entity.update(cx, |app, cx| {
                                app.notify_user(
                                    "Reporting contacts is managed from your primary phone.",
                                    crate::app::notices::Tone::Info,
                                    cx,
                                );
                            });
                        }),
                    ))
                })
                .child(info_row(
                    "info-delete",
                    ProductIcon::WaCiDelete,
                    "Delete chat".to_string(),
                    None,
                    None,
                    true,
                    Box::new(move |_, cx| {
                        delete_entity.update(cx, |app, cx| {
                            app.chat_command(
                                Req::ArchiveChat {
                                    chat_jid: delete_jid.clone(),
                                    archive: true,
                                },
                                cx,
                            );
                            app.close_right_drawer(cx);
                        });
                    }),
                )),
        );

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.drawer_header(title, !is_group, cx))
            .child(content)
            .into_any_element()
    }

    fn render_message_info_drawer(
        &self,
        chat_jid: &str,
        message_id: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let msg = self
            .chat_named(chat_jid)
            .and_then(|c| c.messages.iter().find(|m| m.id == message_id));

        let Some(msg) = msg else {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(self.drawer_header("Message info", false, cx))
                .child(
                    div()
                        .p(px(24.0))
                        .text_color(cx.theme().muted_foreground)
                        .child("Message not found"),
                )
                .into_any_element();
        };

        let is_own = self.is_own_number(chat_jid);
        let status = msg.delivery_in(is_own);
        let sent_at = msg
            .timestamp
            .with_timezone(&chrono::Local)
            .format("%b %d, %Y at %H:%M")
            .to_string();
        let time_short = format_time_local(&msg.timestamp);
        let preview = message_preview_text(msg);
        let starred = self.is_message_starred(chat_jid, message_id);
        let product = cx.product();
        let bubble_bg = if msg.is_from_me {
            product.hsla(product.palette.message_sent)
        } else {
            product.hsla(product.palette.message_received)
        };
        let star_entity = cx.entity();
        let star_jid = chat_jid.to_string();
        let star_id = message_id.to_string();

        let (read_label, delivered_label) = match status {
            Some(MessageStatus::Read) => ("Read".to_string(), "Delivered".to_string()),
            Some(MessageStatus::Played) => ("Played".to_string(), "Delivered".to_string()),
            Some(MessageStatus::Delivered) => ("Not read yet".to_string(), "Delivered".to_string()),
            Some(MessageStatus::Sent) => ("Not read yet".to_string(), "Sent to server".to_string()),
            Some(MessageStatus::Pending) => ("Pending".to_string(), "Sending…".to_string()),
            Some(MessageStatus::Failed) => ("Failed".to_string(), "Failed to send".to_string()),
            None => ("Received".to_string(), "Delivered".to_string()),
        };

        let is_group_chat = chat_jid.ends_with("@g.us");
        let is_audio_msg = msg
            .media
            .as_ref()
            .is_some_and(|m| matches!(m.media_type, MediaType::Audio));
        let receipt_report = self
            .message_receipts
            .as_ref()
            .filter(|(c, m, _)| c == chat_jid && m == message_id)
            .map(|(_, _, r)| r);
        let receipts_loading = self.message_receipts_loading.as_ref()
            == Some(&(chat_jid.to_string(), message_id.to_string()));

        let format_receipt_time = |ts_ms: Option<i64>| -> String {
            let Some(ms) = ts_ms else {
                return "—".to_string();
            };
            let Some(dt) = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms) else {
                return "—".to_string();
            };
            let local = dt.with_timezone(&chrono::Local);
            let today = chrono::Local::now().date_naive();
            if local.date_naive() == today {
                format!("Today, {}", local.format("%H:%M"))
            } else if local.date_naive() == today.pred_opt().unwrap_or(today) {
                format!("Yesterday, {}", local.format("%H:%M"))
            } else {
                local.format("%d/%m/%Y, %H:%M").to_string()
            }
        };

        let wa_blue = rgb(0x53BDEB);
        let render_section_header = |icon: AnyElement, title: &'static str, count: Option<usize>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(18.0))
                .pt(px(16.0))
                .pb(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon)
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child(title),
                        ),
                )
                .children(count.map(|n| {
                    div()
                        .text_size(px(12.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(n.to_string())
                }))
        };

        let render_person_row =
            |user_jid: &str, display: &str, subtitle: String, show_divider: bool| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(18.0))
                    .py(px(10.0))
                    .when(show_divider, |el| {
                        el.border_b_1().border_color(cx.theme().border.opacity(0.45))
                    })
                    .child(Avatar::new(user_jid.to_string(), display, px(36.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .truncate()
                                    .child(display.to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(subtitle),
                            ),
                    )
            };

        let mut details = div()
            .flex()
            .flex_col()
            .w_full()
            .border_b_1()
            .border_color(cx.theme().border);

        match receipt_report {
            Some(Ok(report)) => {
                use rwhatsapp_ipc::MessageReceiptStatus as S;
                let played: Vec<_> = report.rows.iter().filter(|r| r.status == S::Played).collect();
                let read: Vec<_> = report.rows.iter().filter(|r| r.status == S::Read).collect();
                let delivered: Vec<_> = report
                    .rows
                    .iter()
                    .filter(|r| r.status == S::Delivered)
                    .collect();
                let pending: Vec<_> = report
                    .rows
                    .iter()
                    .filter(|r| r.status == S::Pending)
                    .collect();
                let show_audio = report.is_audio || is_audio_msg;

                if show_audio {
                    details = details.child(render_section_header(
                        Icon::new(ProductIcon::Mic)
                            .size(px(16.0))
                            .text_color(wa_blue)
                            .into_any_element(),
                        "Played by",
                        report.is_group.then_some(played.len()),
                    ));
                    if played.is_empty() {
                        details = details.child(
                            div()
                                .px(px(18.0))
                                .pb(px(12.0))
                                .text_size(px(13.0))
                                .text_color(cx.theme().muted_foreground)
                                .child("—"),
                        );
                    } else {
                        for (ix, row) in played.iter().enumerate() {
                            let display = row
                                .name
                                .as_deref()
                                .unwrap_or_else(|| row.user_jid.split('@').next().unwrap_or(&row.user_jid));
                            details = details.child(render_person_row(
                                &row.user_jid,
                                display,
                                format_receipt_time(row.timestamp_ms),
                                ix + 1 < played.len(),
                            ));
                        }
                    }
                    details = details.child(div().h(px(1.0)).w_full().bg(cx.theme().border));
                }

                details = details.child(render_section_header(
                    status_ticks(MessageStatus::Read, px(16.0), cx).into_any_element(),
                    if report.is_group { "Read by" } else { "Read" },
                    report.is_group.then_some(read.len()),
                ));
                if read.is_empty() {
                    details = details.child(
                        div()
                            .px(px(18.0))
                            .pb(px(12.0))
                            .text_size(px(13.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(if report.is_group {
                                "—".to_string()
                            } else {
                                read_label.clone()
                            }),
                    );
                } else {
                    for (ix, row) in read.iter().enumerate() {
                        let display = row
                            .name
                            .as_deref()
                            .unwrap_or_else(|| row.user_jid.split('@').next().unwrap_or(&row.user_jid));
                        details = details.child(render_person_row(
                            &row.user_jid,
                            display,
                            format_receipt_time(row.timestamp_ms),
                            ix + 1 < read.len(),
                        ));
                    }
                }
                details = details.child(div().h(px(1.0)).w_full().bg(cx.theme().border));

                details = details.child(render_section_header(
                    status_ticks(MessageStatus::Delivered, px(16.0), cx).into_any_element(),
                    if report.is_group {
                        "Delivered to"
                    } else {
                        "Delivered"
                    },
                    report.is_group.then_some(delivered.len()),
                ));
                if delivered.is_empty() {
                    details = details.child(
                        div()
                            .px(px(18.0))
                            .pb(px(12.0))
                            .text_size(px(13.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(if report.is_group {
                                "—".to_string()
                            } else {
                                delivered_label.clone()
                            }),
                    );
                } else {
                    for (ix, row) in delivered.iter().enumerate() {
                        let display = row
                            .name
                            .as_deref()
                            .unwrap_or_else(|| row.user_jid.split('@').next().unwrap_or(&row.user_jid));
                        details = details.child(render_person_row(
                            &row.user_jid,
                            display,
                            format_receipt_time(row.timestamp_ms),
                            ix + 1 < delivered.len(),
                        ));
                    }
                }

                if report.is_group && !pending.is_empty() {
                    details = details
                        .child(div().h(px(1.0)).w_full().bg(cx.theme().border))
                        .child(render_section_header(
                            Icon::new(ProductIcon::Clock)
                                .size(px(15.0))
                                .text_color(cx.theme().muted_foreground)
                                .into_any_element(),
                            "Remaining",
                            Some(pending.len()),
                        ));
                    for (ix, row) in pending.iter().enumerate() {
                        let display = row
                            .name
                            .as_deref()
                            .unwrap_or_else(|| row.user_jid.split('@').next().unwrap_or(&row.user_jid));
                        details = details.child(render_person_row(
                            &row.user_jid,
                            display,
                            "Not delivered yet".to_string(),
                            ix + 1 < pending.len(),
                        ));
                    }
                }

                details = details
                    .child(div().h(px(1.0)).w_full().bg(cx.theme().border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(18.0))
                            .py(px(14.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .child("Sent"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(sent_at),
                            ),
                    );
            }
            Some(Err(err)) => {
                details = details.child(
                    div()
                        .p(px(18.0))
                        .text_size(px(13.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Could not load receipts: {err}")),
                );
            }
            None => {
                details = details
                    .child(
                        div()
                            .p(px(18.0))
                            .text_size(px(13.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(if receipts_loading {
                                if is_group_chat {
                                    "Loading group receipts…"
                                } else {
                                    "Loading receipts…"
                                }
                            } else {
                                "No receipt details yet"
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(18.0))
                            .pb(px(14.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .child("Sent"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(sent_at),
                            ),
                    );
            }
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.drawer_header("Message info", false, cx))
            .child(
                div()
                    .id("msg-info-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .p(px(18.0))
                            .bg(cx.theme().background)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .flex()
                            .justify_end()
                            .child(
                                div()
                                    .max_w(px(300.0))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(bubble_bg)
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .text_color(cx.theme().foreground)
                                            .child(crate::emoji::styled(preview)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_end()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(time_short),
                                            )
                                            .when_some(status, |el, st| {
                                                el.child(status_ticks(st, px(13.0), cx))
                                            }),
                                    ),
                            ),
                    )
                    .child(details)
                    .child(
                        div().p(px(18.0)).child(
                            Button::new("msg-info-star")
                                .ghost()
                                .w_full()
                                .icon(ProductIcon::WaCiStar)
                                .label(if starred {
                                    "Unstar message"
                                } else {
                                    "Star message"
                                })
                                .cursor_pointer()
                                .on_click(move |_, _window, cx| {
                                    star_entity.update(cx, |app, cx| {
                                        app.toggle_star_message(
                                            star_jid.clone(),
                                            star_id.clone(),
                                            cx,
                                        );
                                    });
                                }),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_starred_drawer(&self, cx: &Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let mut entries: Vec<(String, String, Option<String>, ChatMessage)> = Vec::new();
        for chat in &self.chats {
            for msg in &chat.messages {
                if self.starred_messages.contains(&chat.jid, &msg.id) {
                    entries.push((
                        chat.jid.clone(),
                        chat.name.clone(),
                        chat.avatar_cache_key.clone(),
                        msg.clone(),
                    ));
                }
            }
        }
        entries.sort_by(|a, b| b.3.timestamp.cmp(&a.3.timestamp));

        let mut list = div()
            .id("starred-messages-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();

        if entries.is_empty() {
            list = list.child(
                div()
                    .p(px(28.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Icon::new(ProductIcon::WaCiStar)
                            .size(px(32.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child("No starred messages"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(cx.theme().muted_foreground)
                            .text_center()
                            .child(
                                "Right-click any message and choose Star message to save it here.",
                            ),
                    ),
            );
        } else {
            let hover = cx.theme().list_hover;
            for (idx, (jid, chat_name, avatar_key, msg)) in entries.into_iter().enumerate() {
                let open_entity = entity.clone();
                let open_jid = jid.clone();
                let unstar_entity = entity.clone();
                let unstar_jid = jid.clone();
                let unstar_id = msg.id.clone();
                let time = format_list_time(&msg.timestamp);
                let preview = message_preview_text(&msg);

                list = list.child(
                    div()
                        .id(("starred-row", idx))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .px(px(16.0))
                        .py(px(12.0))
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(move |_, window, cx| {
                            open_entity.update(cx, |app, cx| {
                                app.select_chat(open_jid.clone(), ChatOpen::ToCompose, window, cx);
                            });
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Avatar::new(jid, &chat_name, px(28.0))
                                        .picture(avatar_key, self.media_cache())
                                        .on(cx.theme().sidebar),
                                )
                                .child(
                                    parts::one_line()
                                        .flex_1()
                                        .text_size(px(13.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(cx.theme().foreground)
                                        .child(crate::emoji::styled(chat_name)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(time),
                                )
                                .child(
                                    Button::new(("unstar-item", idx))
                                        .ghost()
                                        .xsmall()
                                        .icon(ProductIcon::WaCiStar)
                                        .tooltip("Unstar")
                                        .cursor_pointer()
                                        .on_click(move |_, _window, cx| {
                                            cx.stop_propagation();
                                            unstar_entity.update(cx, |app, cx| {
                                                app.toggle_star_message(
                                                    unstar_jid.clone(),
                                                    unstar_id.clone(),
                                                    cx,
                                                );
                                            });
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(cx.theme().secondary)
                                .text_size(px(13.5))
                                .text_color(cx.theme().foreground)
                                .child(crate::emoji::styled(preview)),
                        ),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.drawer_header("Starred messages", false, cx))
            .child(list)
            .into_any_element()
    }

    /// Official WhatsApp Desktop per-chat Media, Docs, and Links browser inside the right drawer.
    fn render_chat_media_drawer(
        &self,
        chat_jid: &str,
        active_tab: ChatMediaTab,
        cx: &Context<Self>,
    ) -> AnyElement {
        let entity = cx.entity();
        let back_entity = entity.clone();
        let back_jid = chat_jid.to_string();
        let hover_row = cx.theme().list_hover;
        let primary = cx.theme().primary;

        let tab_btn = |id: &'static str, tab: ChatMediaTab, label: &'static str| {
            let e = entity.clone();
            let jid = chat_jid.to_string();
            let is_active = tab == active_tab;
            div()
                .id(id)
                .flex_1()
                .py(px(12.0))
                .flex()
                .justify_center()
                .cursor_pointer()
                .border_b_2()
                .border_color(if is_active {
                    primary
                } else {
                    gpui::transparent_black()
                })
                .text_size(px(14.0))
                .font_weight(if is_active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(if is_active {
                    primary
                } else {
                    cx.theme().muted_foreground
                })
                .on_click(move |_, _window, cx| {
                    e.update(cx, |app, cx| app.open_chat_media(jid.clone(), tab, cx));
                })
                .child(label)
        };

        let header = div()
            .h(px(60.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(14.0))
            .px(px(14.0))
            .child(
                div()
                    .id("chat-media-back")
                    .size(px(36.0))
                    .rounded_full()
                    .hover(move |s| s.bg(hover_row))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(move |_, _window, cx| {
                        back_entity.update(cx, |app, cx| app.open_chat_info(back_jid.clone(), cx));
                    })
                    .child(
                        Icon::new(IconName::ArrowLeft)
                            .size(px(18.0))
                            .text_color(cx.theme().foreground),
                    ),
            )
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .child("Media, links and docs"),
            );

        let tabs = div()
            .w_full()
            .flex()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(tab_btn("cm-tab-media", ChatMediaTab::Media, "Media"))
            .child(tab_btn("cm-tab-docs", ChatMediaTab::Docs, "Docs"))
            .child(tab_btn("cm-tab-links", ChatMediaTab::Links, "Links"));

        let mut body = div()
            .id("chat-media-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.0));

        let index = self.chat_media_index.get(chat_jid);
        if let Some(chat) = self.chat_named(chat_jid) {
            match active_tab {
                ChatMediaTab::Media => {
                    let mut grid = div().flex().flex_wrap().gap(px(6.0));
                    let mut seen_ids = HashSet::new();
                    let mut count = 0usize;
                    for msg in chat.messages.iter().rev() {
                        if let Some(media) = &msg.media
                            && matches!(media.media_type, MediaType::Image | MediaType::Video)
                        {
                            seen_ids.insert(msg.id.clone());
                            count += 1;
                            let open_entity = entity.clone();
                            let open_id = msg.id.clone();
                            let chat_jid_for_tile = chat_jid.to_string();
                            let tile = div()
                                .id(("cm-tile", count))
                                .size(px(120.0))
                                .rounded(px(8.0))
                                .overflow_hidden()
                                .bg(cx.theme().secondary)
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, window, cx| {
                                    open_entity.update(cx, |app, cx| {
                                        if let Some(dto) = app
                                            .chat_media_index
                                            .get(&chat_jid_for_tile)
                                            .and_then(|index| {
                                                index
                                                    .messages
                                                    .iter()
                                                    .find(|message| message.id == open_id)
                                            })
                                            .cloned()
                                        {
                                            app.open_drawer_media_item(
                                                chat_jid_for_tile.clone(),
                                                dto,
                                                window,
                                                cx,
                                            );
                                        } else {
                                            if !app.open_gallery_video(
                                                &chat_jid_for_tile,
                                                &open_id,
                                                window,
                                                cx,
                                            ) {
                                                app.open_media_viewer(&open_id, window, cx);
                                            }
                                        }
                                    });
                                });
                            let tile = if let Some(render_img) =
                                index.and_then(|i| i.thumbnails.get(&msg.id))
                            {
                                tile.child(
                                    img(gpui::ImageSource::Render(render_img.clone()))
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                )
                            } else if !media.data.is_empty()
                                && let Some(retained) = self.get_decoded_image(&msg.id, media, cx)
                            {
                                tile.child(
                                    img(retained.source(false))
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                )
                            } else {
                                tile.child(
                                    Icon::new(if media.media_type == MediaType::Video {
                                        ProductIcon::Film
                                    } else {
                                        ProductIcon::Image
                                    })
                                    .size(px(28.0))
                                    .text_color(cx.theme().muted_foreground),
                                )
                            };
                            grid = grid.child(tile);
                        }
                    }
                    // Also include older media items from the full SQLite store index
                    if let Some(idx) = index {
                        for dto in idx.messages.iter().take(CHAT_MEDIA_DRAWER_LIMIT) {
                            if seen_ids.contains(&dto.id)
                                || !matches!(dto.kind.as_str(), "image" | "video")
                            {
                                continue;
                            }
                            count += 1;
                            let open_entity = entity.clone();
                            let open_jid = chat_jid.to_string();
                            let open_dto = dto.clone();
                            let is_video = dto.kind == "video";
                            let tile = div()
                                .id(("cm-tile", count))
                                .relative()
                                .size(px(120.0))
                                .rounded(px(8.0))
                                .overflow_hidden()
                                .bg(cx.theme().secondary)
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, window, cx| {
                                    open_entity.update(cx, |app, cx| {
                                        app.open_drawer_media_item(
                                            open_jid.clone(),
                                            open_dto.clone(),
                                            window,
                                            cx,
                                        );
                                    });
                                });
                            let tile = if let Some(render_img) = idx.thumbnails.get(&dto.id) {
                                tile.child(
                                    img(gpui::ImageSource::Render(render_img.clone()))
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                )
                                .when(is_video, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .size(px(34.0))
                                            .rounded_full()
                                            .bg(gpui::black().opacity(0.55))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                Icon::new(ProductIcon::Play)
                                                    .size(px(16.0))
                                                    .text_color(gpui::white()),
                                            ),
                                    )
                                })
                            } else {
                                tile.child(
                                    Icon::new(if is_video {
                                        ProductIcon::Film
                                    } else {
                                        ProductIcon::Image
                                    })
                                    .size(px(28.0))
                                    .text_color(cx.theme().muted_foreground),
                                )
                            };
                            grid = grid.child(tile);
                        }
                    }
                    if count == 0 {
                        body = body.child(
                            div()
                                .p(px(24.0))
                                .text_center()
                                .text_color(cx.theme().muted_foreground)
                                .child("No media loaded in this chat yet."),
                        );
                    } else {
                        body = body.child(grid);
                    }
                }
                ChatMediaTab::Docs => {
                    let mut col = div().flex().flex_col().gap(px(6.0));
                    let mut count = 0usize;
                    for msg in chat.messages.iter().rev() {
                        if let Some(media) = &msg.media
                            && media.media_type == MediaType::Document
                        {
                            count += 1;
                            let fname = media
                                .file_name
                                .clone()
                                .unwrap_or_else(|| "Document".to_string());
                            let date = format_list_time(&msg.timestamp);
                            col = col.child(
                                div()
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .rounded(px(10.0))
                                    .bg(cx.theme().secondary.opacity(0.6))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(
                                        Icon::new(ProductIcon::FileText)
                                            .size(px(20.0))
                                            .text_color(rgb(0x7F66FF)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                parts::one_line()
                                                    .text_size(px(14.0))
                                                    .text_color(cx.theme().foreground)
                                                    .child(fname),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(date),
                                            ),
                                    ),
                            );
                        }
                    }
                    if count == 0 {
                        body = body.child(
                            div()
                                .p(px(24.0))
                                .text_center()
                                .text_color(cx.theme().muted_foreground)
                                .child("No documents in this chat."),
                        );
                    } else {
                        body = body.child(col);
                    }
                }
                ChatMediaTab::Links => {
                    let mut col = div().flex().flex_col().gap(px(6.0));
                    let mut count = 0usize;
                    for msg in chat.messages.iter().rev() {
                        if msg.content.contains("http://") || msg.content.contains("https://") {
                            count += 1;
                            let url = msg
                                .content
                                .split_whitespace()
                                .find(|w| w.starts_with("http://") || w.starts_with("https://"))
                                .unwrap_or(&msg.content)
                                .to_string();
                            let open_url = url.clone();
                            let date = format_list_time(&msg.timestamp);
                            col = col.child(
                                div()
                                    .id(("cm-link", count))
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .rounded(px(10.0))
                                    .bg(cx.theme().secondary.opacity(0.6))
                                    .hover(move |s| s.bg(hover_row))
                                    .cursor_pointer()
                                    .on_click(move |_, _window, cx| {
                                        cx.open_url(&open_url);
                                    })
                                    .child(
                                        parts::one_line()
                                            .text_size(px(13.5))
                                            .text_color(primary)
                                            .child(url),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(date),
                                    ),
                            );
                        }
                    }
                    if count == 0 {
                        body = body.child(
                            div()
                                .p(px(24.0))
                                .text_center()
                                .text_color(cx.theme().muted_foreground)
                                .child("No links in this chat."),
                        );
                    } else {
                        body = body.child(col);
                    }
                }
            }
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(tabs)
            .child(body)
            .into_any_element()
    }

    /// Official WhatsApp Desktop Reactions inspector: shows who reacted to a message
    /// with which WhatsApp color emoji, with `All` + per-emoji filter tabs and click-to-remove.
    fn render_reactions_drawer(
        &self,
        chat_jid: &str,
        message_id: &str,
        filter_emoji: Option<&str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let entity = cx.entity();
        let primary = cx.theme().primary;
        let hover_row = cx.theme().list_hover;

        let Some(chat) = self.chat_named(chat_jid) else {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(self.drawer_header("Reactions", false, cx))
                .into_any_element();
        };
        let Some(msg) = chat.messages.iter().find(|m| m.id == message_id) else {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(self.drawer_header("Reactions", false, cx))
                .into_any_element();
        };

        let mut groups: Vec<(String, Vec<String>)> = msg
            .reactions
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
        let total: usize = groups.iter().map(|(_, v)| v.len()).sum();

        // Filter tabs: "All N" + each unique emoji with count
        let mut tabs = div()
            .w_full()
            .flex()
            .items_center()
            .px(px(12.0))
            .gap(px(4.0))
            .border_b_1()
            .border_color(cx.theme().border);

        {
            let e = entity.clone();
            let jid = chat_jid.to_string();
            let mid = message_id.to_string();
            let active = filter_emoji.is_none();
            tabs = tabs.child(
                div()
                    .id("react-tab-all")
                    .px(px(12.0))
                    .py(px(10.0))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active {
                        primary
                    } else {
                        gpui::transparent_black()
                    })
                    .text_size(px(13.5))
                    .font_weight(if active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if active {
                        primary
                    } else {
                        cx.theme().muted_foreground
                    })
                    .on_click(move |_, _window, cx| {
                        e.update(cx, |app, cx| {
                            app.open_reactions_drawer(jid.clone(), mid.clone(), None, cx);
                        });
                    })
                    .child(format!("All {total}")),
            );
        }

        for (idx, (emoji, senders)) in groups.iter().enumerate() {
            let e = entity.clone();
            let jid = chat_jid.to_string();
            let mid = message_id.to_string();
            let em = emoji.clone();
            let active = filter_emoji == Some(emoji.as_str());
            tabs = tabs.child(
                div()
                    .id(("react-tab", idx))
                    .px(px(10.0))
                    .py(px(10.0))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active {
                        primary
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_click(move |_, _window, cx| {
                        e.update(cx, |app, cx| {
                            app.open_reactions_drawer(
                                jid.clone(),
                                mid.clone(),
                                Some(em.clone()),
                                cx,
                            );
                        });
                    })
                    .child(
                        div()
                            .font_family(crate::emoji::FAMILY)
                            .text_size(px(15.0))
                            .child(emoji.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(if active {
                                primary
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(senders.len().to_string()),
                    ),
            );
        }

        // Reactor rows
        let mut rows = div()
            .id("reactions-list-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .py(px(8.0));

        let mut row_ix = 0usize;
        for (emoji, senders) in &groups {
            if let Some(f) = filter_emoji
                && f != emoji
            {
                continue;
            }
            for sender_jid in senders {
                row_ix += 1;
                let is_self = sender_jid == "me"
                    || self.account_jid.as_deref() == Some(sender_jid.as_str())
                    || self.account_lid.as_deref() == Some(sender_jid.as_str());
                let name = if is_self {
                    "You".to_string()
                } else {
                    self.chat_named(sender_jid)
                        .map(|c| c.name.clone())
                        .or_else(|| chat.participants.get(sender_jid).cloned())
                        .unwrap_or_else(|| {
                            sender_jid
                                .split('@')
                                .next()
                                .unwrap_or(sender_jid)
                                .to_string()
                        })
                };
                let avatar_key = self
                    .chat_named(sender_jid)
                    .and_then(|c| c.avatar_cache_key.clone());
                let remove_entity = entity.clone();
                let remove_id = message_id.to_string();
                let remove_emoji = emoji.clone();

                rows = rows.child(
                    div()
                        .id(("reactor-row", row_ix))
                        .mx(px(8.0))
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .when(is_self, move |el| {
                            el.cursor_pointer()
                                .hover(move |s| s.bg(hover_row))
                                .on_click(move |_, window, cx| {
                                    remove_entity.update(cx, |app, cx| {
                                        app.toggle_reaction(&remove_id, &remove_emoji, window, cx);
                                    });
                                })
                        })
                        .child(
                            Avatar::new(sender_jid.clone(), &name, px(40.0))
                                .picture(avatar_key, self.media_cache())
                                .on(cx.theme().sidebar),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    parts::one_line()
                                        .text_size(px(15.0))
                                        .text_color(cx.theme().foreground)
                                        .child(crate::emoji::styled(name)),
                                )
                                .when(is_self, |el| {
                                    el.child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Click to remove"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .font_family(crate::emoji::FAMILY)
                                .text_size(px(22.0))
                                .child(emoji.clone()),
                        ),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.drawer_header("Reactions", false, cx))
            .child(tabs)
            .child(rows)
            .into_any_element()
    }
}
