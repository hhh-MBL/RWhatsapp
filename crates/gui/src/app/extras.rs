use super::*;
use rwhatsapp_core::MediaType;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};
#[derive(Default)]
pub(super) struct Extras {
    root: PathBuf,
    pub(super) config: Value,
    pub(super) opened_unread: Option<(String, usize)>,
    playing: bool,
    stamp: Option<std::time::SystemTime>,
}
fn launch(root: PathBuf, data: Value, audio: Option<Arc<Vec<u8>>>) {
    std::thread::spawn(move || {
        let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
        else {
            return;
        };
        if let Ok(mut child) = Command::new(dir.join("tools-env/Scripts/python.exe"))
            .arg("-I")
            .arg(dir.join("rwtools.py"))
            .arg(root)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .spawn()
        {
            if let Some(mut pipe) = child.stdin.take() {
                let _ = writeln!(pipe, "{data}");
                if let Some(bytes) = audio {
                    let _ = pipe.write_all(&bytes);
                }
            }
            let _ = child.wait();
        }
    });
}
impl WhatsAppApp {
    pub(super) fn tools_root(&self) -> Option<PathBuf> {
        let id = self.account_jid.as_ref().filter(|s| !s.is_empty())?;
        let key: String = id.bytes().map(|b| format!("{b:02x}")).collect();
        Some(
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join("RWhatsappTools")
                .join(key),
        )
    }
    pub(crate) fn open_tools(&self, jid: &str, id: &str) {
        let Some(root) = self.tools_root() else {
            return;
        };
        let jid = if jid.is_empty() {
            self.conversations()
                .next()
                .map_or("", |chat| chat.jid.as_str())
        } else {
            jid
        };
        let Some(chat) = self.chat_named(jid) else {
            return;
        };
        let msg = chat.messages.iter().find(|m| m.id == id);
        let audio = msg
            .and_then(|m| m.media.as_ref())
            .filter(|m| matches!(m.media_type, MediaType::Audio))
            .map(|m| m.data.clone());
        let texts: Vec<_> = chat
            .messages
            .iter()
            .rev()
            .filter(|m| !m.is_from_me)
            .take(
                (chat.unread_count as usize).max(
                    self.extras
                        .opened_unread
                        .as_ref()
                        .filter(|(key, _)| key == jid)
                        .map_or(0, |(_, n)| *n),
                ),
            )
            .map(|m| m.content.as_str())
            .collect();
        launch(
            root,
            json!({"mode":"open","jid":jid,"name":chat.name,"text":msg.map(|m|&m.content),"voice":audio.is_some(),"unread":texts.into_iter().rev().collect::<Vec<_>>(),"he":crate::i18n::Language::current().code()=="he"}),
            audio,
        );
    }
    pub(crate) fn folder_mark(&self, jid: &str) -> &str {
        self.extras.config["chats"][jid]["color"]
            .as_str()
            .unwrap_or("")
    }
    pub(super) fn extra_notification(&self, jid: &str, title: &str, body: &str) -> bool {
        let Some(root) = self.tools_root() else {
            return false;
        };
        let cfg = &self.extras.config;
        let sound = cfg["chats"][jid]["sound"]
            .as_str()
            .is_some_and(|v| !v.is_empty());
        if sound || cfg["history"] == true || cfg["chats"][jid]["translate"] == true {
            launch(
                root,
                json!({"mode":"notice","jid":jid,"name":title,"text":body}),
                None,
            );
        }
        sound
    }
    pub(super) fn tick_tools(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.tools_root() else {
            self.extras = Extras::default();
            return;
        };
        if root != self.extras.root {
            self.extras = Extras {
                root: root.clone(),
                ..Default::default()
            };
            self.invalidate_chat_cache();
        }
        let path = root.join("settings.json");
        let stamp = fs::metadata(&path).and_then(|m| m.modified()).ok();
        if stamp != self.extras.stamp {
            self.extras.config = fs::read(path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            self.extras.stamp = stamp;
            self.invalidate_chat_cache();
            cx.notify();
        }
        let playing = self.audio_player.is_playing();
        if playing && !self.extras.playing && self.extras.config["pause"] == true {
            launch(root.clone(), json!({"mode":"pause"}), None);
        }
        self.extras.playing = playing;
        let Ok(files) = fs::read_dir(root.join("queue")) else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(time) = file
                .file_name()
                .to_str()
                .and_then(|s| s.split('_').next()?.parse::<i64>().ok())
            else {
                continue;
            };
            if time > now {
                continue;
            }
            let Some(job) = fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            let (Some(jid), Some(text)) = (job["jid"].as_str(), job["text"].as_str()) else {
                continue;
            };
            let send = job["mode"] == "send";
            if send
                && (!self.is_connected() || self.client.is_none() || self.chat_named(jid).is_none())
            {
                continue;
            }
            let claim = path.with_extension("claimed");
            if fs::rename(&path, &claim).is_err() {
                continue;
            }
            if send {
                if !self.send_text_to(jid, text, None, cx) {
                    let _ = fs::rename(claim, path);
                    continue;
                }
                cx.notify();
            } else {
                launch(root.clone(), job, None);
            }
            let _ = fs::remove_file(claim);
        }
    }
}

pub(crate) fn transcript_label() -> &'static str {
    if crate::i18n::Language::current().code() == "he" {
        "תמלול הודעה קולית"
    } else {
        "Transcribe voice message"
    }
}

fn transcribe_audio(audio: &[u8]) -> Result<String, String> {
    let dir = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = dir
        .parent()
        .ok_or("RWhatsapp installation directory is unavailable")?;
    let mut child = Command::new(dir.join("tools-env/Scripts/python.exe"))
        .arg("-I")
        .arg(dir.join("rwtools.py"))
        .arg("--transcribe")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let write = child
        .stdin
        .take()
        .ok_or("Could not open transcription input")?
        .write_all(audio);
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    write.map_err(|e| e.to_string())?;
    let result: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "Transcription failed to start")?;
    if let Some(error) = result["error"].as_str() {
        return Err(error.to_owned());
    }
    result["text"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "No transcript returned".to_owned())
}

impl WhatsAppApp {
    pub(crate) fn transcribe_voice(&mut self, jid: &str, id: &str, cx: &mut Context<Self>) {
        use super::drawers::RightDrawer;
        let Some(media) = self
            .chat_named(jid)
            .and_then(|chat| chat.messages.iter().find(|msg| msg.id == id))
            .and_then(|msg| msg.media.as_ref())
            .filter(|media| matches!(media.media_type, MediaType::Audio))
        else {
            return;
        };
        let bytes = media.data.clone();
        let download = if bytes.is_empty() {
            self.client
                .as_ref()
                .zip(media.downloadable.clone())
                .map(|(client, media)| client.download_downloadable_media(media))
        } else {
            None
        };
        let request = Self::next_local_id("transcript");
        self.right_drawer = Some(RightDrawer::Transcript {
            request: request.clone(),
            text: if crate::i18n::Language::current().code() == "he" {
                "מתמלל במחשב…".into()
            } else {
                "Transcribing on this PC…".into()
            },
            ready: false,
        });
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = async {
                let data = if !bytes.is_empty() {
                    bytes
                } else if let Some(rx) = download {
                    super::download_with_timeout(rx)
                        .await
                        .map_err(|e| e.to_string())?
                } else {
                    return Err("Voice message unavailable. Reconnect and try again.".into());
                };
                let (tx, rx) = smol::channel::bounded(1);
                std::thread::spawn(move || {
                    let _ = tx.send_blocking(transcribe_audio(&data));
                });
                rx.recv()
                    .await
                    .map_err(|_| "Transcription stopped".to_owned())?
            }
            .await;
            let _ = entity.update(cx, |app, cx| {
                if let Some(RightDrawer::Transcript {
                    request: active,
                    text,
                    ready,
                }) = &mut app.right_drawer
                    && active == &request
                {
                    *ready = result.as_ref().is_ok_and(|text| !text.is_empty());
                    *text = match result {
                        Ok(text) if text.is_empty() => "No speech detected.".into(),
                        Ok(text) => text,
                        Err(error) => error,
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
