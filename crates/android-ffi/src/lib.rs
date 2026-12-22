//! UniFFI facade over `rwhatsapp-session` for the ViewOnce Android companion app.
//!
//! All WhatsApp protocol, noise handshake, Signal encryption, and media decryption
//! are delegated directly to `rwhatsapp-session` and `whatsapp-rust`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(unix)]
use log::error;
use log::{info, warn};
use rwhatsapp_core::{
    AccountId, ChatMessage, DownloadableMedia, MediaType, MessageCardKind, UiEvent,
};
use rwhatsapp_session::{StoreRegistry, UiEventReceiver, WhatsAppClient};
use sha2::{Digest, Sha256};
use wacore::download::MediaType as DownloadMediaType;

uniffi::setup_scaffolding!();

/// Error type exposed across UniFFI.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{reason}")]
    Message { reason: String },
}

impl From<String> for FfiError {
    fn from(reason: String) -> Self {
        Self::Message { reason }
    }
}

impl From<&str> for FfiError {
    fn from(reason: &str) -> Self {
        Self::Message {
            reason: reason.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MediaKindFfi {
    Image,
    Video,
    Audio,
    Doc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Paired,
    LoggedOut,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Session {
    pub pair_code: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct QrFrame {
    pub code: String,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PairResult {
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ChatSummary {
    pub jid: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MediaDownloadRequest {
    pub direct_path: String,
    pub media_key: Vec<u8>,
    pub file_enc_sha256: Vec<u8>,
    pub file_sha256: Vec<u8>,
    pub static_url: Option<String>,
    pub file_length: u64,
    pub mime_type: String,
    pub kind: MediaKindFfi,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MediaDownloadResult {
    pub sha256_hex: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum RecoveryResult {
    Recovered { sha256_hex: String, size_bytes: u64 },
    ResendRequested { request_id: Option<String> },
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ViewOnceArrivedEvent {
    pub chat_jid: String,
    pub chat_name: Option<String>,
    pub sender_jid: String,
    pub sender_name: Option<String>,
    pub message_id: String,
    pub kind: MediaKindFfi,
    pub mime_type: String,
    pub timestamp_ms: i64,
    pub is_stub: bool,
    pub duration_secs: Option<u32>,
    pub waveform: Option<Vec<u8>>,
    pub download_request: Option<MediaDownloadRequest>,
    pub inline_bytes: Option<Vec<u8>>,
}

#[uniffi::export(callback_interface)]
pub trait ViewOnceEventListener: Send + Sync {
    fn on_view_once_arrived(&self, event: ViewOnceArrivedEvent);
    fn on_state_changed(&self, state: ConnectionState, detail: Option<String>);
    fn on_pair_result(&self, result: PairResult);
    fn on_qr_frame(&self, frame: QrFrame);
}

struct SessionSlot {
    client: WhatsAppClient,
    pump_started: bool,
}

#[derive(uniffi::Object)]
pub struct ViewOnceCore {
    db_path: String,
    listener: Arc<Box<dyn ViewOnceEventListener>>,
    slot: Mutex<Option<SessionSlot>>,
    rt: tokio::runtime::Runtime,
}

#[uniffi::export]
impl ViewOnceCore {
    #[uniffi::constructor]
    pub fn new(
        db_path: String,
        listener: Box<dyn ViewOnceEventListener>,
    ) -> Result<Arc<Self>, FfiError> {
        init_logging();
        ensure_private_parent(&db_path)?;
        chmod_0600_db(&db_path);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("viewonce-ffi-rt")
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to create tokio runtime: {e}"))?;

        let client = build_client(&db_path)?;
        Ok(Arc::new(Self {
            db_path,
            listener: Arc::new(listener),
            slot: Mutex::new(Some(SessionSlot {
                client,
                pump_started: false,
            })),
            rt,
        }))
    }

    /// Connect to WhatsApp using the stored session (or begin pairing handshake).
    pub fn connect(&self) -> Result<(), FfiError> {
        let mut guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
        if guard.is_none() {
            *guard = Some(SessionSlot {
                client: build_client(&self.db_path)?,
                pump_started: false,
            });
        }
        let slot = guard.as_mut().ok_or("No client slot")?;
        if slot.pump_started {
            return Ok(());
        }

        self.listener
            .on_state_changed(ConnectionState::Connecting, None);

        let rx = slot
            .client
            .start()
            .map_err(|e| format!("Failed to start WhatsApp client: {e}"))?;
        slot.pump_started = true;
        chmod_0600_db(&self.db_path);

        let listener = Arc::clone(&self.listener);
        let db_path = self.db_path.clone();
        let rt_handle = self.rt.handle().clone();
        std::thread::Builder::new()
            .name("viewonce-event-pump".to_string())
            .spawn(move || pump_events(rt_handle, rx, listener, &db_path))
            .map_err(|e| format!("Failed to spawn event pump: {e}"))?;

        Ok(())
    }

    /// Disconnect from WhatsApp cleanly without wiping credentials.
    pub fn disconnect(&self) {
        if let Ok(mut guard) = self.slot.lock()
            && let Some(slot) = guard.take()
        {
            slot.client.shutdown();
            self.listener
                .on_state_changed(ConnectionState::Disconnected, None);
        }
    }

    /// Disconnect and wipe the stored session database.
    pub fn logout(&self) -> Result<(), FfiError> {
        if let Ok(mut guard) = self.slot.lock()
            && let Some(slot) = guard.take()
        {
            slot.client.shutdown();
        }
        wipe_db_files(&self.db_path)?;
        self.listener
            .on_state_changed(ConnectionState::LoggedOut, Some("Logged out".to_string()));
        Ok(())
    }

    /// Pair as an Android companion device using a phone-number pairing code.
    /// Waits briefly for cold-start handshake so the very first tap never fails
    /// with "no session yet".
    pub fn pair_with_code(&self, phone: String) -> Result<Session, FfiError> {
        self.connect()?;
        let deadline = std::time::Duration::from_secs(10);
        let started = wacore::time::Instant::now();
        let view = loop {
            let task = {
                let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
                let slot = guard.as_ref().ok_or("Session not initialized")?;
                slot.client.request_pair_code(phone.clone(), true)
            };
            match self.rt.block_on(task) {
                Ok(Ok(view)) => break view,
                Ok(Err(e))
                    if (e.contains("no session yet") || e.contains("not connected"))
                        && started.elapsed() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                Ok(Err(e)) => return Err(FfiError::Message { reason: e }),
                Err(_) => {
                    return Err(FfiError::Message {
                        reason: "Pairing task cancelled".to_string(),
                    });
                }
            }
        };
        Ok(Session {
            pair_code: view.code,
            expires_at_ms: view.expires_at_ms,
        })
    }

    /// Start connection so QR frames stream to `on_qr_frame`.
    pub fn start_qr_pairing(&self) -> Result<(), FfiError> {
        self.connect()
    }

    /// Send a played receipt for a view-once / voice message.
    pub fn send_played_receipt(&self, chat_jid: String, msg_id: String) -> Result<(), FfiError> {
        let task = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.mark_audio_played(chat_jid, msg_id, || true)
        };
        self.rt
            .block_on(task)
            .map_err(|_| FfiError::Message {
                reason: "Receipt task cancelled".to_string(),
            })?
            .map_err(|e| FfiError::Message { reason: e })
    }

    /// Request the primary phone via PDO (`PLACEHOLDER_MESSAGE_RESEND`) to resend
    /// a server-withheld view-once stub. Properly awaits the task and returns
    /// the PDO request id (if any) or the real error.
    pub fn request_resend(
        &self,
        chat_jid: String,
        msg_id: String,
    ) -> Result<Option<String>, FfiError> {
        let task = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.request_placeholder_resend(chat_jid, msg_id)
        };
        self.rt
            .block_on(task)
            .map_err(|_| FfiError::Message {
                reason: "Resend task cancelled".to_string(),
            })?
            .map_err(|e| FfiError::Message { reason: e })
    }

    /// Download media from the stored proto by `(chat_jid, msg_id)`, automatically
    /// asking the primary phone via `media_reupload` if the CDN link expired (403/410)
    /// or `direct_path` was missing but a 32-byte `media_key` survived.
    pub fn download_media_by_id(
        &self,
        chat_jid: String,
        msg_id: String,
        dest_path: String,
    ) -> Result<MediaDownloadResult, FfiError> {
        let task = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.download_media_by_id(chat_jid, msg_id, true)
        };
        let bytes = self
            .rt
            .block_on(task)
            .map_err(|_| FfiError::Message {
                reason: "Download task cancelled".to_string(),
            })?
            .map_err(|e| FfiError::Message { reason: e })?;
        write_verified_file(&bytes, Path::new(&dest_path))
    }

    /// Smart multi-tier recovery for an older view-once message:
    /// 1) Try stored proto download + automatic `media_reupload` (works even if
    ///    `direct_path` was stripped or expired, as long as `media_key` exists).
    /// 2) Otherwise fall back to awaited `PLACEHOLDER_MESSAGE_RESEND` (PDO).
    pub fn recover_view_once(
        &self,
        chat_jid: String,
        msg_id: String,
        dest_path: String,
    ) -> Result<RecoveryResult, FfiError> {
        match self.download_media_by_id(chat_jid.clone(), msg_id.clone(), dest_path) {
            Ok(res) => Ok(RecoveryResult::Recovered {
                sha256_hex: res.sha256_hex,
                size_bytes: res.size_bytes,
            }),
            Err(FfiError::Message { reason })
                if reason.contains("carries no downloadable media")
                    || reason.contains("no media key")
                    || reason.contains("not found") =>
            {
                let request_id = self.request_resend(chat_jid, msg_id)?;
                Ok(RecoveryResult::ResendRequested { request_id })
            }
            Err(e) => Err(e),
        }
    }

    /// Return every chat stored locally (including archived), without the UI's
    /// `HISTORY_CHAT_LIMIT` cap.
    pub fn list_all_chats(&self) -> Result<Vec<ChatSummary>, FfiError> {
        let task = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.list_all_chats()
        };
        let rows = self
            .rt
            .block_on(task)
            .map_err(|_| FfiError::Message {
                reason: "Chat list task cancelled".to_string(),
            })?
            .map_err(|e| FfiError::Message { reason: e })?;
        Ok(rows
            .into_iter()
            .map(|(jid, name)| ChatSummary { jid, name })
            .collect())
    }

    /// Scan every chat and every message in the local SQLite store for
    /// view-once messages (bypassing `HistoryLoaded`'s chat/message caps).
    pub fn scan_all_view_once(&self) -> Result<Vec<ViewOnceArrivedEvent>, FfiError> {
        let task = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.scan_all_view_once()
        };
        let rows = self
            .rt
            .block_on(task)
            .map_err(|_| FfiError::Message {
                reason: "Scan task cancelled".to_string(),
            })?
            .map_err(|e| FfiError::Message { reason: e })?;
        Ok(rows
            .into_iter()
            .filter_map(|(chat_jid, chat_name, msg)| {
                let sender_name = msg.sender_name.clone();
                extract_view_once(&chat_jid, chat_name, &msg, sender_name)
            })
            .collect())
    }

    /// Ask the primary phone for older history messages in `chat_jid` via
    /// on-demand history sync (`fetch_message_history`).
    pub fn backfill_history(&self, chat_jid: String, count: u32) -> Result<u64, FfiError> {
        let task = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.history_backfill(chat_jid, count as i64)
        };
        let cov = self
            .rt
            .block_on(task)
            .map_err(|_| FfiError::Message {
                reason: "Backfill task cancelled".to_string(),
            })?
            .map_err(|e| FfiError::Message { reason: e })?;
        Ok(cov.stored_count.max(0) as u64)
    }

    /// Download, decrypt, SHA-256 verify, and atomically write media to `dest_path`.
    /// Never logs media keys.
    pub fn download_and_decrypt_media(
        &self,
        req: MediaDownloadRequest,
        dest_path: String,
    ) -> Result<MediaDownloadResult, FfiError> {
        let dl = DownloadableMedia {
            direct_path: req.direct_path,
            media_key: req.media_key,
            file_enc_sha256: req.file_enc_sha256,
            file_sha256: req.file_sha256,
            static_url: req.static_url,
            is_thumbnail: false,
            file_length: req.file_length,
            mime_type: req.mime_type,
            duration_secs: None,
            download_type: match req.kind {
                MediaKindFfi::Image => DownloadMediaType::Image,
                MediaKindFfi::Video => DownloadMediaType::Video,
                MediaKindFfi::Audio => DownloadMediaType::Audio,
                MediaKindFfi::Doc => DownloadMediaType::Document,
            },
        };

        let rx = {
            let guard = self.slot.lock().map_err(|_| "Session lock poisoned")?;
            let slot = guard.as_ref().ok_or("Not connected")?;
            slot.client.download_downloadable_media(dl)
        };

        let bytes = self
            .rt
            .block_on(rx)
            .map_err(|_| "Download channel closed".to_string())?
            .map_err(|e| FfiError::Message { reason: e })?;

        write_verified_file(&bytes, Path::new(&dest_path))
    }
}

/// Compute SHA-256 and atomically write plaintext media bytes with 0600 permissions.
pub fn write_verified_file(bytes: &[u8], dest: &Path) -> Result<MediaDownloadResult, FfiError> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create media dir: {e}"))?;
    }
    let digest = Sha256::digest(bytes);
    let sha256_hex = hex::encode(digest);
    let size_bytes = bytes.len() as u64;

    let tmp_path = dest.with_extension("tmp");
    std::fs::write(&tmp_path, bytes).map_err(|e| format!("Failed to write media file: {e}"))?;
    chmod_0600(&tmp_path);
    std::fs::rename(&tmp_path, dest).map_err(|e| format!("Failed to finalize media file: {e}"))?;
    chmod_0600(dest);

    Ok(MediaDownloadResult {
        sha256_hex,
        size_bytes,
    })
}

fn build_client(db_path: &str) -> Result<WhatsAppClient, FfiError> {
    let stores = Arc::new(StoreRegistry::new(db_path.to_string()));
    WhatsAppClient::new_for_account_with_registry(AccountId::LEGACY, stores)
        .map_err(|e| FfiError::Message {
            reason: format!("Failed to initialize WhatsApp client: {e}"),
        })
}

fn pump_events(
    rt_handle: tokio::runtime::Handle,
    mut rx: UiEventReceiver,
    listener: Arc<Box<dyn ViewOnceEventListener>>,
    db_path: &str,
) {
    while let Some(event) = rt_handle.block_on(rx.recv()) {
        match event {
            UiEvent::Connected => {
                chmod_0600_db(db_path);
                listener.on_state_changed(ConnectionState::Connected, None);
            }
            UiEvent::Disconnected(reason) => {
                listener.on_state_changed(ConnectionState::Disconnected, Some(reason));
            }
            UiEvent::LoggedOut(reason) => {
                listener.on_state_changed(ConnectionState::LoggedOut, Some(reason));
            }
            UiEvent::PairSuccess => {
                chmod_0600_db(db_path);
                listener.on_pair_result(PairResult {
                    success: true,
                    error: None,
                });
                listener.on_state_changed(ConnectionState::Paired, None);
            }
            UiEvent::QrCode { code, timeout_secs } => {
                listener.on_qr_frame(QrFrame { code, timeout_secs });
            }
            UiEvent::MessageReceived {
                chat_jid,
                message,
                sender_name,
                chat_name,
                ..
            } => {
                if let Some(ev) = extract_view_once(&chat_jid, chat_name, &message, sender_name) {
                    info!(
                        "View-once arrived in chat={} msg={} stub={}",
                        redact_jid(&chat_jid),
                        ev.message_id,
                        ev.is_stub
                    );
                    listener.on_view_once_arrived(ev);
                }
            }
            UiEvent::HistoryLoaded { chats, .. } => {
                for chat in chats {
                    for message in &chat.messages {
                        if let Some(ev) = extract_view_once(
                            &chat.jid,
                            Some(chat.name.clone()),
                            message,
                            message.sender_name.clone(),
                        ) {
                            listener.on_view_once_arrived(ev);
                        }
                    }
                }
            }
            UiEvent::Error(err) => {
                warn!("WhatsApp session error: {err}");
            }
            _ => {}
        }
    }
    info!("ViewOnce event pump exited");
}

fn extract_view_once(
    chat_jid: &str,
    chat_name: Option<String>,
    msg: &ChatMessage,
    sender_name: Option<String>,
) -> Option<ViewOnceArrivedEvent> {
    if let Some(media) = &msg.media
        && media.is_view_once
    {
        let kind = match media.media_type {
            MediaType::Image | MediaType::Sticker => MediaKindFfi::Image,
            MediaType::Video => MediaKindFfi::Video,
            MediaType::Audio => MediaKindFfi::Audio,
            MediaType::Document => MediaKindFfi::Doc,
        };
        let download_request = media.downloadable.as_ref().map(|dl| MediaDownloadRequest {
            direct_path: dl.direct_path.clone(),
            media_key: dl.media_key.clone(),
            file_enc_sha256: dl.file_enc_sha256.clone(),
            file_sha256: dl.file_sha256.clone(),
            static_url: dl.static_url.clone(),
            file_length: dl.file_length,
            mime_type: dl.mime_type.clone(),
            kind,
        });
        let inline_bytes = if !media.data.is_empty() && !media.data_is_preview {
            Some((*media.data).clone())
        } else {
            None
        };
        let is_stub = download_request.is_none() && inline_bytes.is_none();
        return Some(ViewOnceArrivedEvent {
            chat_jid: chat_jid.to_string(),
            chat_name,
            sender_jid: msg.sender.clone(),
            sender_name,
            message_id: msg.id.clone(),
            kind,
            mime_type: media.mime_type.clone(),
            timestamp_ms: msg.timestamp.timestamp_millis(),
            is_stub,
            duration_secs: media.duration_secs,
            waveform: media.waveform.as_ref().map(|w| (**w).clone()),
            download_request,
            inline_bytes,
        });
    }

    if let Some(card) = &msg.card
        && card.kind == MessageCardKind::ViewOnce
    {
        let kind = match card.title.to_ascii_lowercase().as_str() {
            t if t.contains("video") => MediaKindFfi::Video,
            t if t.contains("voice") || t.contains("audio") => MediaKindFfi::Audio,
            _ => MediaKindFfi::Image,
        };
        return Some(ViewOnceArrivedEvent {
            chat_jid: chat_jid.to_string(),
            chat_name,
            sender_jid: msg.sender.clone(),
            sender_name,
            message_id: msg.id.clone(),
            kind,
            mime_type: match kind {
                MediaKindFfi::Video => "video/mp4".to_string(),
                MediaKindFfi::Audio => "audio/ogg".to_string(),
                _ => "image/jpeg".to_string(),
            },
            timestamp_ms: msg.timestamp.timestamp_millis(),
            is_stub: true,
            duration_secs: None,
            waveform: None,
            download_request: None,
            inline_bytes: None,
        });
    }

    None
}

/// Redact JIDs for logcat so phone numbers / user IDs never leak in plain text.
pub fn redact_jid(jid: &str) -> String {
    let Some((user, domain)) = jid.split_once('@') else {
        return "[redacted]".to_string();
    };
    let tail: String = user.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("***{tail}@{domain}")
}

fn ensure_private_parent(db_path: &str) -> Result<(), FfiError> {
    if let Some(parent) = Path::new(db_path).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create store directory: {e}"))?;
    }
    Ok(())
}

fn wipe_db_files(db_path: &str) -> Result<(), FfiError> {
    for suffix in ["", "-wal", "-shm"] {
        let p = PathBuf::from(format!("{db_path}{suffix}"));
        match std::fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Failed to wipe {db_path}{suffix}: {e}").into()),
        }
    }
    Ok(())
}

fn chmod_0600_db(db_path: &str) {
    for suffix in ["", "-wal", "-shm"] {
        chmod_0600(Path::new(&format!("{db_path}{suffix}")));
    }
}

#[cfg(unix)]
fn chmod_0600(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        if let Err(e) = std::fs::set_permissions(path, perms) {
            error!("Failed to chmod 0600 {}: {e}", path.display());
        }
    }
}

#[cfg(not(unix))]
fn chmod_0600(_path: &Path) {}

fn init_logging() {
    #[cfg(target_os = "android")]
    {
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("ViewOnceCore"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rwhatsapp_core::{MessageStatus, SystemNotice};

    #[test]
    fn redact_jid_hides_user_prefix() {
        assert_eq!(redact_jid("15551234567@s.whatsapp.net"), "***4567@s.whatsapp.net");
        assert_eq!(redact_jid("invalid"), "[redacted]");
    }

    #[test]
    fn write_verified_file_hashes_and_writes() {
        let dir = std::env::temp_dir().join("viewonce_ffi_test");
        let _ = std::fs::remove_dir_all(&dir);
        let dest = dir.join("sample.bin");
        let res = write_verified_file(b"hello view once", &dest).expect("write");
        assert_eq!(res.size_bytes, 15);
        assert_eq!(res.sha256_hex.len(), 64);
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello view once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_view_once_detects_stub_card() {
        let ts = chrono::DateTime::from_timestamp_millis(wacore::time::now_millis()).unwrap();
        let msg = ChatMessage {
            id: "MSG-1".into(),
            sender: "15550001111@s.whatsapp.net".into(),
            sender_name: Some("Alice".into()),
            content: String::new(),
            is_text: false,
            timestamp: ts,
            is_from_me: false,
            is_read: false,
            media: None,
            reactions: Default::default(),
            status: MessageStatus::Delivered,
            quoted: None,
            revoked: false,
            edited: false,
            system: None::<SystemNotice>,
            poll: None,
            business: None,
            link_preview: None,
            card: Some(rwhatsapp_core::MessageCard {
                kind: MessageCardKind::ViewOnce,
                title: "View-once video".into(),
                subtitle: None,
            }),
        };
        let ev = extract_view_once("15550001111@s.whatsapp.net", None, &msg, None).unwrap();
        assert!(ev.is_stub);
        assert_eq!(ev.kind, MediaKindFfi::Video);
        assert_eq!(ev.message_id, "MSG-1");
    }
}
