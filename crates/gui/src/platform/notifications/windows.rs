//! Native Windows toast notifications matching official WhatsApp Desktop:
//! - Registered under `RWhatsapp` with the official green WhatsApp app icon (`IconUri`).
//! - Circular sender avatar (`placement="appLogoOverride" hint-crop="circle"`).
//! - Inline quick-reply text box (`Type a reply`) and `Send` action button
//!   matching `WhatsApp.Root.dll` (`quickReplyInputBoxId` / `action=quickReply`).
//! - Clicking the toast opens the conversation; submitting a reply sends it
//!   directly without stealing window focus.

use std::collections::{HashMap, VecDeque, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Poll, Waker};

use futures_lite::future::poll_fn;
use portable_atomic::{AtomicU64, Ordering};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::UI::Notifications::{
    ToastActivatedEventArgs, ToastNotification, ToastNotificationManager,
};
use windows::core::{HSTRING, IInspectable, Interface as _, h};

use super::NotificationActivation;
use crate::platform::window_identity::APP_ID;

const APP_DISPLAY_NAME: &str = "RWhatsapp";
const QUICK_REPLY_INPUT_ID: &str = "quickReplyInputBoxId";
const QUICK_REPLY_ACTION_ARG: &str = "action=quickReply";
const NOTIFICATION_ICON_PNG: &[u8] = include_bytes!("../../../assets/notification-icon.png");

struct TagState {
    generation: u64,
    lane: Arc<Mutex<()>>,
}

struct ActivationQueue {
    items: VecDeque<NotificationActivation>,
    waker: Option<Waker>,
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
static TAG_STATES: OnceLock<Mutex<HashMap<String, TagState>>> = OnceLock::new();
static ACTIVATIONS: OnceLock<Mutex<ActivationQueue>> = OnceLock::new();
static LIVE_TOASTS: OnceLock<Mutex<HashMap<String, ToastNotification>>> = OnceLock::new();
static REGISTERED_AUMID: OnceLock<()> = OnceLock::new();

fn activations() -> &'static Mutex<ActivationQueue> {
    ACTIVATIONS.get_or_init(|| {
        Mutex::new(ActivationQueue {
            items: VecDeque::new(),
            waker: None,
        })
    })
}

fn live_toasts() -> &'static Mutex<HashMap<String, ToastNotification>> {
    LIVE_TOASTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn push_activation(activation: NotificationActivation) {
    let mut queue = activations()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    queue.items.push_back(activation);
    if let Some(waker) = queue.waker.take() {
        waker.wake();
    }
}

fn begin_tag_submission(tag: &str) -> (u64, Arc<Mutex<()>>) {
    let states = TAG_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = states.entry(tag.to_string()).or_insert_with(|| TagState {
        generation: 0,
        lane: Arc::new(Mutex::new(())),
    });
    state.generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
    (state.generation, Arc::clone(&state.lane))
}

fn is_current_tag_submission(tag: &str, generation: u64) -> bool {
    TAG_STATES
        .get()
        .and_then(|states| states.lock().ok())
        .and_then(|states| states.get(tag).map(|state| state.generation == generation))
        .unwrap_or(false)
}

fn ensure_aumid_registered() {
    REGISTERED_AUMID.get_or_init(|| {
        let icon_path = write_notification_icon();
        let result = windows_registry::CURRENT_USER
            .create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
            .and_then(|key| {
                key.set_string("DisplayName", APP_DISPLAY_NAME)?;
                key.set_string("IconBackgroundColor", "00000000")?;
                if let Some(path) = icon_path.as_deref().and_then(Path::to_str) {
                    key.set_string("IconUri", path)?;
                }
                Ok(())
            });
        if let Err(error) = result {
            log::warn!("failed to register RWhatsapp AppUserModelId: {error}");
        }
    });
}

fn write_notification_icon() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("RWhatsapp"))
        .unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&base).ok()?;
    let path = base.join("rwhatsapp-notification-icon.png");
    let needs_write = std::fs::read(&path)
        .map(|existing| existing != NOTIFICATION_ICON_PNG)
        .unwrap_or(true);
    if needs_write {
        std::fs::write(&path, NOTIFICATION_ICON_PNG).ok()?;
    }
    Some(path)
}

pub(super) fn request_authorization() {
    ensure_aumid_registered();
}

pub(super) fn request_gesture_authorization() {}

pub(super) fn clear_notifications() {
    if let Ok(mut queue) = activations().lock() {
        queue.items.clear();
    }
    let toasts: Vec<ToastNotification> = live_toasts()
        .lock()
        .map(|mut map| map.drain().map(|(_, t)| t).collect())
        .unwrap_or_default();
    if toasts.is_empty() {
        return;
    }
    if let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
    {
        for toast in toasts {
            let _ = notifier.Hide(&toast);
        }
    }
}

pub(super) async fn next_notification_activation() -> NotificationActivation {
    poll_fn(|cx| {
        let mut queue = activations()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(item) = queue.items.pop_front() {
            Poll::Ready(item)
        } else {
            queue.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    })
    .await
}

pub(super) fn show_notification_with_avatar(
    tag: &str,
    title: &str,
    body: &str,
    avatar: impl Fn() -> Option<Arc<Vec<u8>>> + Send + Sync + 'static,
) -> bool {
    ensure_aumid_registered();
    let tag = tag.to_string();
    let title = title.to_string();
    let body = body.to_string();
    let (generation, lane) = begin_tag_submission(&tag);
    std::thread::spawn(move || {
        let avatar_bytes = avatar();
        let _guard = lane.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if !is_current_tag_submission(&tag, generation) {
            return;
        }
    let avatar_path = avatar_bytes
        .as_deref()
        .and_then(|bytes| stage_avatar_file(&tag, bytes))
        .or_else(|| stage_fallback_avatar(&tag));
    if let Err(error) = post_toast(&tag, &title, &body, avatar_path.as_deref()) {
            log::warn!("failed to deliver Windows toast notification: {error}");
        }
    });
    true
}

fn post_toast(
    tag: &str,
    title: &str,
    body: &str,
    avatar_path: Option<&Path>,
) -> windows::core::Result<()> {
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
    let document = build_toast_document(title, body, avatar_path)?;
    let toast = ToastNotification::CreateToastNotification(&document)?;

    let short_tag = hashed_toast_tag(tag);
    toast.SetTag(&HSTRING::from(short_tag))?;
    toast.SetGroup(&HSTRING::from("messages"))?;

    let activation_tag = tag.to_string();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_sender, args| {
            let mut activation = NotificationActivation::Open(activation_tag.clone());
            if let Some(toast_args) = args
                .as_ref()
                .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
            {
                let arg_str = toast_args
                    .Arguments()
                    .ok()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if arg_str == QUICK_REPLY_ACTION_ARG
                    && let Some(reply_text) = extract_quick_reply(&toast_args)
                {
                    activation = NotificationActivation::QuickReply {
                        tag: activation_tag.clone(),
                        text: reply_text,
                    };
                }
            }
            push_activation(activation);
            Ok(())
        },
    ))?;

    if let Some(previous) = live_toasts()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(tag))
    {
        let _ = notifier.Hide(&previous);
    }
    notifier.Show(&toast)?;
    if let Ok(mut map) = live_toasts().lock() {
        map.insert(tag.to_string(), toast);
    }
    Ok(())
}

fn extract_quick_reply(args: &ToastActivatedEventArgs) -> Option<String> {
    let input = args.UserInput().ok()?;
    let value = input.Lookup(&HSTRING::from(QUICK_REPLY_INPUT_ID)).ok()?;
    let prop = value.cast::<IPropertyValue>().ok()?;
    let text = prop.GetString().ok()?.to_string();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn build_toast_document(
    title: &str,
    body: &str,
    avatar_path: Option<&Path>,
) -> windows::core::Result<XmlDocument> {
    let document = XmlDocument::new()?;
    let toast = document.CreateElement(h!("toast"))?;
    toast.SetAttribute(h!("launch"), h!("open"))?;
    document.AppendChild(&toast)?;

    let visual = document.CreateElement(h!("visual"))?;
    toast.AppendChild(&visual)?;

    let binding = document.CreateElement(h!("binding"))?;
    binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
    visual.AppendChild(&binding)?;

    if let Some(src) = avatar_path.and_then(Path::to_str) {
        let image = document.CreateElement(h!("image"))?;
        image.SetAttribute(h!("placement"), h!("appLogoOverride"))?;
        image.SetAttribute(h!("hint-crop"), h!("circle"))?;
        image.SetAttribute(h!("src"), &HSTRING::from(src))?;
        binding.AppendChild(&image)?;
    }

    for line in [title, body] {
        let text = document.CreateElement(h!("text"))?;
        text.SetInnerText(&HSTRING::from(line))?;
        binding.AppendChild(&text)?;
    }

    let actions = document.CreateElement(h!("actions"))?;
    toast.AppendChild(&actions)?;

    let input = document.CreateElement(h!("input"))?;
    input.SetAttribute(h!("id"), h!("quickReplyInputBoxId"))?;
    input.SetAttribute(h!("type"), h!("text"))?;
    input.SetAttribute(h!("placeHolderContent"), h!("Type a reply"))?;
    actions.AppendChild(&input)?;

    let action = document.CreateElement(h!("action"))?;
    action.SetAttribute(h!("content"), h!("Send"))?;
    action.SetAttribute(h!("arguments"), h!("action=quickReply"))?;
    action.SetAttribute(h!("hint-inputId"), h!("quickReplyInputBoxId"))?;
    actions.AppendChild(&action)?;

    let audio = document.CreateElement(h!("audio"))?;
    audio.SetAttribute(h!("silent"), h!("true"))?;
    toast.AppendChild(&audio)?;

    Ok(document)
}

fn hashed_toast_tag(tag: &str) -> String {
    let mut hasher = DefaultHasher::new();
    tag.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn toast_avatar_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("RWhatsapp").join("toast-avatars"))
        .unwrap_or_else(|| std::env::temp_dir().join("rwhatsapp-toast-avatars"));
    std::fs::create_dir_all(&base).ok()?;
    Some(base)
}

fn stage_avatar_file(tag: &str, bytes: &[u8]) -> Option<PathBuf> {
    if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    tag.hash(&mut hasher);
    bytes.hash(&mut hasher);
    let hash = hasher.finish();

    let dir = toast_avatar_dir()?;

    if let Some(ext) = native_toast_image_ext(bytes) {
        let path = dir.join(format!("{hash:016x}.{ext}"));
        if !path.exists() {
            std::fs::write(&path, bytes).ok()?;
        }
        return Some(path);
    }

    // WhatsApp avatars are occasionally WebP; transcode to PNG so Windows Toast
    // reliably displays `appLogoOverride`.
    let path = dir.join(format!("{hash:016x}.png"));
    if !path.exists() {
        let decoded = image::load_from_memory(bytes).ok()?;
        decoded
            .save_with_format(&path, image::ImageFormat::Png)
            .ok()?;
    }
    Some(path)
}

/// Generates a clean WhatsApp-styled silhouette circle PNG when a chat has no
/// cached profile picture yet, so every toast shows a circular avatar.
fn stage_fallback_avatar(tag: &str) -> Option<PathBuf> {
    let dir = toast_avatar_dir()?;
    let path = dir.join(format!("fallback-{}.png", hashed_toast_tag(tag)));
    if path.exists() {
        return Some(path);
    }
    const SIZE: u32 = 96;
    let mut img = image::RgbaImage::from_pixel(SIZE, SIZE, image::Rgba([0x0b, 0x30, 0x35, 0xff]));
    let fg = image::Rgba([0x4b, 0xc6, 0xb5, 0xff]);
    // Simple head + shoulders silhouette matching WhatsApp default contact avatar.
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 - 48.0;
            let fy_head = y as f32 - 36.0;
            let fy_body = y as f32 - 92.0;
            let in_head = fx * fx + fy_head * fy_head <= 15.0 * 15.0;
            let in_body = (fx * fx) / (30.0 * 30.0) + (fy_body * fy_body) / (34.0 * 34.0) <= 1.0
                && y >= 56;
            if in_head || in_body {
                img.put_pixel(x, y, fg);
            }
        }
    }
    img.save_with_format(&path, image::ImageFormat::Png).ok()?;
    Some(path)
}

fn native_toast_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_xml_matches_whatsapp_desktop_layout() {
        let doc = build_toast_document(
            "✨ אבא",
            "הי רולו יש לאלה יום הולדת.",
            Some(Path::new(r"C:\Temp\avatar.jpg")),
        )
        .expect("toast XML builds");
        let xml = doc.GetXml().expect("xml string").to_string();
        assert!(xml.contains(r#"template="ToastGeneric""#), "{xml}");
        assert!(xml.contains(r#"placement="appLogoOverride""#), "{xml}");
        assert!(xml.contains(r#"hint-crop="circle""#), "{xml}");
        assert!(xml.contains(r#"C:\Temp\avatar.jpg"#), "{xml}");
        assert!(xml.contains("✨ אבא"), "{xml}");
        assert!(xml.contains(r#"id="quickReplyInputBoxId""#), "{xml}");
        assert!(xml.contains(r#"placeHolderContent="Type a reply""#), "{xml}");
        assert!(xml.contains(r#"content="Send""#), "{xml}");
        assert!(xml.contains(r#"arguments="action=quickReply""#), "{xml}");
        assert!(xml.contains(r#"hint-inputId="quickReplyInputBoxId""#), "{xml}");
        assert!(xml.contains(r#"silent="true""#), "{xml}");
    }
}
