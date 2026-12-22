//! Desktop actions over the account-selected daemon command connection.
use super::{ChatOpen, WhatsAppApp, notices::Tone};
use gpui::{App, Context, Entity, Window, div, prelude::*, px};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Selectable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
};
use rwhatsapp_ipc::wire::{request::ClientRequest as Req, response::DaemonResponse as Res};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Contacts,
    Group,
    Calls,
    CallPeople,
    CallFavorite,
    CallReview,
    CallNumber,
    Media,
    Poll,
    Vote,
    PollInfo,
    Share,
    Sticker,
    Event,
    Profile,
    Camera,
    TextReply,
}
impl Panel {
    pub fn title(self) -> &'static str {
        match self {
            Self::Contacts => "New chat",
            Self::Group => "New group",
            Self::Calls => "Calls",
            Self::CallPeople => "Start call",
            Self::CallFavorite => "Add favorite",
            Self::CallReview => "Call contact",
            Self::CallNumber => "Call a number",
            Self::Media => "Media, links and docs",
            Self::Poll => "Create poll",
            Self::Vote => "Replace your vote",
            Self::PollInfo => "Poll votes",
            Self::Share => "Share contact as text",
            Self::Sticker => "Create sticker",
            Self::Event => "Share event as text",
            Self::Profile => "Profile",
            Self::Camera => "Camera",
            Self::TextReply => "Reply as text",
        }
    }
    fn compose(self) -> bool {
        matches!(
            self,
            Self::Vote
                | Self::Share
                | Self::Poll
                | Self::Sticker
                | Self::Event
                | Self::Camera
                | Self::TextReply
        )
    }
}
#[derive(Clone)]
struct Row {
    key: String,
    name: String,
    detail: String,
    message: Option<String>,
}
pub(super) struct Sheet {
    kind: Panel,
    watch: Option<gpui::Subscription>,
    media_tab: MediaTab,
    media_search: bool,
    thumbnails: std::collections::HashMap<(String, String), std::sync::Arc<gpui::Image>>,
    target: Option<String>,
    fields: Vec<Entity<InputState>>,
    rows: Vec<Row>,
    selected: BTreeSet<String>,
    loading: bool,
    busy: bool,
    multi: bool,
    limit: usize,
    poll_id: String,
    error: String,
    serial: u64,
    image: Option<std::sync::Arc<gpui::Image>>,
    sticker: Option<Vec<u8>>,
}
#[cfg(not(target_family = "wasm"))]
pub(super) fn execute(
    account: i32,
    mut request: Req,
    data: Option<Vec<u8>>,
) -> Result<Res, String> {
    use rwhatsapp_ipc::{IpcClient, wire::envelope::CURRENT_PROTOCOL_VERSION};
    let mut staged = None;
    if let Req::SendSticker { file_path, .. } = &mut request {
        use std::io::Write;
        let mut f = tempfile::Builder::new()
            .suffix(".webp")
            .tempfile()
            .map_err(|e| e.to_string())?;
        f.write_all(&data.ok_or("Missing sticker")?)
            .map_err(|e| e.to_string())?;
        *file_path = f.path().to_str().ok_or("Invalid file path")?.to_owned();
        staged = Some(f);
    }
    let _keep_alive = staged;
    let mut client = IpcClient::connect().map_err(|e| e.to_string())?;
    let read_only = matches!(request, Req::ListCalls { .. } | Req::ListContacts { .. });
    let hello = Req::Hello {
        protocol: CURRENT_PROTOCOL_VERSION,
        client_name: "rwhatsapp-gui".into(),
        local_account: Some(account),
        account_selection: true,
        read_only,
        session_events: false,
    };
    match client.request(hello).map_err(|e| e.message)? {
        Res::AccountSelected { local_account } if local_account == account => {}
        _ => return Err("The daemon did not confirm the current account.".into()),
    }
    client.request(request).map_err(|e| e.message)
}
#[cfg(target_family = "wasm")]
pub(super) fn execute(_: i32, _: Req, _: Option<Vec<u8>>) -> Result<Res, String> {
    Err("This action requires the desktop client.".into())
}

fn poll_options(values: &[String]) -> Result<Vec<String>, String> {
    let options: Vec<String> = values
        .iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if !(2..=12).contains(&options.len())
        || options
            .iter()
            .map(|s| s.to_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            != options.len()
    {
        return Err("Enter 2 to 12 distinct options.".into());
    }
    Ok(options)
}
impl WhatsAppApp {
    pub fn chat_command(&mut self, req: Req, cx: &mut Context<Self>) {
        self.run_desktop(req, None, cx)
    }
    fn run_desktop(&mut self, req: Req, serial: Option<u64>, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            self.notify_user("Connect to WhatsApp first.", Tone::Problem, cx);
            self.sheet = None;
            cx.notify();
            return;
        };
        let account = client.account().get();
        let generation = self.document_state_generation;
        let data = if matches!(req, Req::SendSticker { .. }) {
            self.sheet.as_ref().and_then(|s| s.sticker.clone())
        } else {
            None
        };
        let task = cx.background_spawn(async move { execute(account, req, data) });
        cx.spawn(async move |app, cx| {
            let reply = task.await;
            let _ = app.update(cx, |app, cx| {
                if app.document_state_generation != generation
                    || app.client.as_ref().map(|c| c.account().get()) != Some(account)
                {
                    return;
                }
                let active = serial.is_some() && app.sheet.as_ref().map(|s| s.serial) == serial;
                match reply {
                    Ok(Res::Contacts { contacts }) if active => {
                        let sheet = app.sheet.as_mut().unwrap();
                        sheet.loading = false;
                        for c in contacts {
                            if !c.jid.ends_with("@s.whatsapp.net") && !c.jid.ends_with("@lid") {
                                continue;
                            }
                            let phone = c.phone.unwrap_or_else(|| {
                                if c.jid.ends_with("@lid") {
                                    String::new()
                                } else {
                                    c.jid.split('@').next().unwrap_or("").into()
                                }
                            });
                            let name = c
                                .alias
                                .or(c.name)
                                .or(c.push_name)
                                .unwrap_or_else(|| phone.clone());
                            if !name.is_empty() {
                                sheet.rows.push(Row {
                                    key: c.jid,
                                    name,
                                    detail: phone,
                                    message: None,
                                });
                            }
                        }
                        sheet.rows.sort_by_cached_key(|r| r.name.to_lowercase());
                        let mut seen = BTreeSet::new();
                        sheet.rows.retain(|r| seen.insert(r.key.clone()));
                    }
                    Ok(Res::ContactCheck {
                        phone,
                        is_registered,
                        jid,
                    }) if active => {
                        let s = app.sheet.as_mut().unwrap();
                        s.busy = false;
                        if let Some(jid) = jid.filter(|_| is_registered) {
                            s.kind = Panel::CallReview;
                            s.target = Some(jid);
                            s.fields.clear();
                            s.rows.push(Row {
                                key: String::new(),
                                name: format!("+{phone}"),
                                detail: String::new(),
                                message: None,
                            });
                        } else {
                            s.error = "This number could not be resolved on WhatsApp.".into();
                        }
                    }
                    Ok(Res::ContactCheck { .. } | Res::Contacts { .. } | Res::Calls { .. }) => {}
                    Ok(result) => {
                        if active {
                            app.sheet = None
                        }
                        if let Some(client) = &app.client {
                            client.reload_history();
                        }
                        if let Res::GroupCreated { jid } = result {
                            app.ensure_chat(&jid);
                            app.notify_user("Group created.", Tone::Info, cx);
                        }
                    }
                    Err(e) => {
                        if active {
                            let sheet = app.sheet.as_mut().unwrap();
                            sheet.busy = false;
                            sheet.loading = false;
                            sheet.error = e;
                        } else if serial.is_none()
                            || !matches!(app.sheet.as_ref(),Some(s) if s.loading)
                        {
                            app.notify_user(e, Tone::Problem, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn open_panel(&mut self, kind: Panel, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.as_ref().is_some_and(|s| s.busy) {
            return;
        }
        if kind.compose()
            && (!self.can_send() || self.selected_chat.is_none() || self.edit_draft.is_some())
        {
            self.notify_user("Open a connected conversation first.", Tone::Problem, cx);
            return;
        }
        if kind == Panel::Calls {
            self.open_calls_page(window, cx);
            return;
        }
        self.dismiss_sheet(cx);
        let mut labels = match kind {
            Panel::Poll => vec!["Question", "Option 1", "Option 2"],
            Panel::Group => vec!["Group name", "Search contacts"],
            Panel::Contacts => vec!["Search contacts or enter international number"],
            Panel::Media => vec!["Search media"],
            Panel::CallNumber => vec!["International phone number"],
            Panel::Event => vec!["Event title", "Date and time", "Location or link"],
            Panel::CallReview
            | Panel::Vote
            | Panel::PollInfo
            | Panel::Profile
            | Panel::Sticker
            | Panel::Camera
            | Panel::TextReply => {
                vec![]
            }
            _ => vec!["Search"],
        };
        if kind == Panel::Poll {
            labels.extend(std::iter::repeat_n("Optional answer", 10));
        }
        let mut fields = vec![];
        for label in labels {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(label));
            cx.subscribe(&input, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            fields.push(input);
        }
        if let Some(input) = fields.first().filter(|_| kind != Panel::Media) {
            input.update(cx, |v, cx| v.focus(window, cx));
        } else {
            self.root_focus.focus(window, cx)
        }
        let mut rows = Vec::new();
        if kind == Panel::Media {
            let mut items: Vec<_> = self
                .chats
                .iter()
                .flat_map(|chat| {
                    chat.messages
                        .iter()
                        .filter(|m| {
                            !m.revoked
                                && (m.media.is_some()
                                    || m.content.contains("https://")
                                    || m.content.contains("http://"))
                        })
                        .map(move |m| (chat, m))
                })
                .collect();
            items.sort_unstable_by_key(|(_, m)| std::cmp::Reverse(m.timestamp));
            for (chat, m) in items.into_iter().take(500) {
                let label = m
                    .media
                    .as_ref()
                    .map(|m| format!("{:?}", m.media_type))
                    .unwrap_or_else(|| "Link".into());
                rows.push(Row {
                    key: chat.jid.clone(),
                    name: chat.name.clone(),
                    detail: format!(
                        "{} · {}  {}",
                        label,
                        crate::utils::format_status_time(&m.timestamp),
                        m.content.chars().take(60).collect::<String>()
                    ),
                    message: Some(m.id.clone()),
                });
            }
        }
        if kind == Panel::Profile {
            if let Some(summary) = self.account_summary() {
                rows.push(Row {
                    key: String::new(),
                    name: summary.name,
                    detail: summary.status,
                    message: None,
                });
            }
        }
        let request = match kind {
            Panel::CallFavorite
            | Panel::CallPeople
            | Panel::Contacts
            | Panel::Group
            | Panel::Share => Some(Req::ListContacts {
                query: None,
                limit: 2000,
            }),
            _ => None,
        };
        self.sheet_serial = self.sheet_serial.wrapping_add(1);
        let serial = self.sheet_serial;
        self.sheet = Some(Sheet {
            watch: None,
            media_tab: MediaTab::Photos,
            media_search: false,
            thumbnails: Default::default(),
            kind,
            target: self.selected_chat.clone(),
            fields,
            rows,
            selected: BTreeSet::new(),
            loading: request.is_some(),
            busy: false,
            multi: false,
            limit: 0,
            poll_id: String::new(),
            error: String::new(),
            serial,
            image: None,
            sticker: None,
        });
        if kind == Panel::Media {
            self.load_gallery_thumbnails(serial, cx);
        }
        if let Some(req) = request {
            self.run_desktop(req, Some(serial), cx)
        }
        cx.notify();
    }
    pub fn review_reply(
        &mut self,
        jid: &str,
        id: &str,
        label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_chat.as_deref() != Some(jid) {
            return;
        }
        self.open_panel(Panel::TextReply, window, cx);
        if let Some(s) = self
            .sheet
            .as_mut()
            .filter(|s| s.kind == Panel::TextReply && !s.busy)
        {
            s.poll_id = id.into();
            s.rows.push(Row {
                key: String::new(),
                name: label,
                detail: String::new(),
                message: None,
            });
        }
    }
    pub(super) fn dismiss_sheet(&mut self, cx: &mut Context<Self>) -> bool {
        if self.sheet.as_ref().is_some_and(|s| s.kind == Panel::Camera) {
            self.cancel_camera_preview(cx);
        }
        self.sheet.take().is_some()
    }
    fn capture_photo(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = self.camera_preview_image(cx) else {
            return;
        };
        if self.sheet.as_ref().and_then(|s| s.target.as_ref()) != self.selected_chat.as_ref() {
            return;
        }
        let Some((jid, reply, epoch)) = self.prepare_incoming_files(cx) else {
            return;
        };
        self.dismiss_sheet(cx);
        cx.notify();
        let task = cx.background_spawn(async move {
            let size = frame.size(0);
            let mut pixels = frame.as_bytes(0)?.to_vec();
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            let img =
                image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?;
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img)
                .to_rgb8()
                .write_to(&mut bytes, image::ImageFormat::Jpeg)
                .ok()?;
            Some(crate::platform::picker::Picked::automatic(
                "Camera.jpg".into(),
                "image/jpeg".into(),
                bytes.into_inner(),
            ))
        });
        cx.spawn(async move |app, cx| {
            let file = task.await;
            let _ = app.update(cx, |app, cx| {
                if !app.finish_incoming_file_read(epoch)
                    || !app.incoming_chat_still_visible(&jid, cx)
                {
                    return;
                }
                if let Some(photo) = file {
                    app.open_confirmation(
                        jid,
                        reply,
                        crate::platform::picker::Chosen {
                            files: vec![photo],
                            refused: vec![],
                        },
                        cx,
                    );
                } else {
                    app.notify_user("Could not capture photo.", Tone::Problem, cx);
                }
            });
        })
        .detach();
    }
    pub fn open_ballot(
        &mut self,
        jid: &str,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_chat.as_deref() != Some(jid) {
            return;
        }
        let Some(poll) = self
            .chat_named(jid)
            .and_then(|c| c.messages.iter().find(|m| m.id == id))
            .and_then(|m| m.poll.clone())
        else {
            return;
        };
        self.open_panel(Panel::Vote, window, cx);
        if let Some(sheet) = self
            .sheet
            .as_mut()
            .filter(|s| s.kind == Panel::Vote && !s.busy)
        {
            sheet.poll_id = id.into();
            sheet.limit = poll.selectable_count as usize;
            if let Some((_, _, choices)) = poll.ballots.get("self") {
                sheet
                    .selected
                    .extend(choices.iter().map(ToString::to_string));
            }
            sheet.selected.insert(index.to_string());
            sheet.rows = poll
                .options
                .iter()
                .enumerate()
                .filter(|(_, o)| !o.is_empty())
                .map(|(ix, o)| Row {
                    key: ix.to_string(),
                    name: o.clone(),
                    detail: String::new(),
                    message: None,
                })
                .collect();
        }
    }

    pub fn open_poll_info(
        &mut self,
        jid: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_chat.as_deref() != Some(jid) {
            return;
        }
        let Some(poll) = self
            .chat_named(jid)
            .and_then(|c| c.messages.iter().find(|m| m.id == id))
            .and_then(|m| m.poll.clone())
        else {
            return;
        };
        self.open_panel(Panel::PollInfo, window, cx);
        if let Some(sheet) = self
            .sheet
            .as_mut()
            .filter(|s| s.kind == Panel::PollInfo && !s.busy)
        {
            sheet.poll_id = poll.question.clone();
            sheet.rows = poll
                .options
                .iter()
                .enumerate()
                .filter(|(_, o)| !o.is_empty())
                .map(|(ix, o)| {
                    let index = ix as u32;
                    let voters: Vec<&str> = poll
                        .ballots
                        .values()
                        .filter(|(_, _, ids)| ids.contains(&index))
                        .map(|(_, name, _)| name.as_str())
                        .collect();
                    let count = voters.len();
                    let detail = if voters.is_empty() {
                        "No votes yet".to_string()
                    } else {
                        voters.join(", ")
                    };
                    Row {
                        key: ix.to_string(),
                        name: format!("{o} ({count})"),
                        detail,
                        message: None,
                    }
                })
                .collect();
        }
    }

    fn select_panel_row(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.as_mut() else { return };
        if s.busy {
            return;
        }
        match s.kind {
            Panel::Group | Panel::Vote | Panel::Share => {
                if !s.selected.remove(&row.key) {
                    if s.kind == Panel::Share {
                        s.selected.clear();
                    }
                    if s.limit > 0 && s.selected.len() >= s.limit {
                        s.error = format!("Choose up to {} answers.", s.limit);
                        cx.notify();
                        return;
                    }
                    s.selected.insert(row.key);
                }
                s.error.clear();
            }
            Panel::CallFavorite => {
                if !self.is_chat_favorite(&row.key) {
                    self.toggle_chat_favorite(&row.key, cx);
                }
                self.sheet = None;
            }
            Panel::CallPeople => self.review_call(row.key, false, window, cx),
            Panel::Profile => {
                self.sheet = None;
                self.open_settings(window, cx);
            }
            Panel::Media if row.message.is_some() && row.detail.starts_with("Video") => {
                self.sheet = None;
                if let Some(id) = row.message {
                    self.open_gallery_video(&row.key, &id, window, cx);
                }
            }
            _ => {
                self.sheet = None;
                if row.key.is_empty() {
                    return;
                }
                self.leave_calls_page(cx);
                self.clear_search(window, cx);
                self.ensure_chat(&row.key);
                self.select_chat(row.key, ChatOpen::ToCompose, window, cx);
                if let Some(id) = row.message {
                    self.jump_to_message(&id, cx);
                }
            }
        }
        cx.notify();
    }
    fn submit_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.as_ref() else { return };
        if s.busy || !self.can_send() {
            return;
        }
        let serial = s.serial;
        let command = s.request(self.selected_chat.as_deref(), cx);
        match command {
            Ok(req) => {
                self.sheet.as_mut().unwrap().busy = true;
                self.run_desktop(req, Some(serial), cx);
            }
            Err(e) => self.sheet.as_mut().unwrap().error = e,
        }
        cx.notify();
    }
    #[cfg(not(target_family = "wasm"))]
    fn choose_sticker(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet.as_mut() else {
            return;
        };
        let serial = sheet.serial;
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |app, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_spawn(async move { make_sticker(&path) })
                .await;
            let _ = app.update(cx, |app, cx| {
                let Some(s) = app.sheet.as_mut().filter(|s| s.serial == serial && !s.busy) else {
                    return;
                };
                match result {
                    Ok(bytes) => {
                        s.error.clear();
                        s.image = Some(std::sync::Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::Webp,
                            bytes.clone(),
                        )));
                        s.sticker = Some(bytes);
                    }
                    Err(e) => {
                        s.error = e;
                        s.sticker = None;
                        s.image = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn render_sheet(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let s = self.sheet.as_ref()?;
        let kind = s.kind;
        if kind == Panel::Media {
            return Some(self.render_gallery(s, window, cx));
        }
        let entity = cx.entity();
        let close = entity.clone();
        let next = entity.clone();
        let submit = entity.clone();
        let mut body = div().flex().flex_col().gap_2().min_w_0().w_full();
        if kind == Panel::CallReview {
            if let Some(row) = s.rows.first() {
                body = body.child(crate::emoji::styled(row.name.clone()));
            }
            for (video, label, icon) in [
                (false, "Voice call", crate::components::ProductIcon::Calls),
                (true, "Video call", crate::components::ProductIcon::Camera),
            ] {
                let target = s.target.clone();
                let app = entity.clone();
                body = body.child(
                    Button::new(("review-call", usize::from(video)))
                        .icon(icon)
                        .label(label)
                        .selected(s.multi == video)
                        .disabled(!self.can_send())
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| {
                                if let Some(jid) = target.clone() {
                                    app.dismiss_sheet(cx);
                                    app.start_call(jid, video, cx);
                                    cx.notify();
                                }
                            })
                        }),
                );
            }
        }
        if kind == Panel::TextReply {
            body=body.child("This sends the label as a regular message. Automated buttons may require a reply on your phone.");
            if let Some(r) = s.rows.first() {
                body = body.child(crate::emoji::styled(r.name.clone()));
            }
        }
        if kind == Panel::Camera {
            let handle = entity.clone();
            if let Some(frame) = self.camera_preview_image(cx) {
                body = body
                    .child(
                        gpui::img(frame)
                            .w_full()
                            .h(px(240.))
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .child(
                        Button::new("take-photo")
                            .primary()
                            .label("Capture photo")
                            .on_click(move |_, _, cx| {
                                handle.update(cx, |a, cx| a.capture_photo(cx))
                            }),
                    );
            } else {
                body = body.child(self.call_device_status(cx)).child(
                    Button::new("camera-start")
                        .label("Start camera")
                        .disabled(self.camera_preview_active(cx))
                        .on_click(move |_, _, cx| {
                            handle.update(cx, |a, cx| {
                                let settings = a.settings.clone();
                                let serial = a.sheet_serial;
                                let sub = cx.observe(&settings, move |a, _, cx| {
                                    if a.sheet_serial == serial {
                                        cx.notify();
                                    }
                                });
                                if let Some(s) = a.sheet.as_mut() {
                                    s.watch = Some(sub);
                                }
                                a.start_camera_preview(cx);
                            })
                        }),
                );
            }
        }
        if kind == Panel::Contacts {
            body = body.child(
                Button::new("new-group")
                    .ghost()
                    .icon(crate::components::ProductIcon::Members)
                    .label("New group")
                    .on_click(move |_, w, cx| {
                        next.update(cx, |a, cx| a.open_panel(Panel::Group, w, cx))
                    }),
            );
        }
        if kind == Panel::Contacts {
            let query = s.fields[0].read(cx).value().to_string();
            let phone = query
                .trim()
                .trim_start_matches('+')
                .replace([' ', '-', '(', ')'], "");
            if (7..=15).contains(&phone.len())
                && phone.bytes().all(|b| b.is_ascii_digit())
                && !phone.starts_with('0')
            {
                let app = entity.clone();
                body = body.child(
                    Button::new("open-phone")
                        .label(format!("Open chat with +{phone}"))
                        .disabled(!self.can_send())
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| {
                                app.dismiss_sheet(cx);
                                app.queue_open_chat(rwhatsapp_core::SendIntent {
                                    phone: phone.clone(),
                                    text: None,
                                });
                                app.retry_pending_open_chat(cx);
                                cx.notify();
                            })
                        }),
                );
            }
        }
        if kind == Panel::Vote {
            body = body.child(format!(
                "Select up to {} answers. Submitting replaces your previous vote on all devices.",
                s.limit
            ));
        }
        if kind == Panel::PollInfo {
            body = body.child(s.poll_id.clone());
        }
        if kind == Panel::Media {
            body = body.child("Recent items in loaded conversations. Select to jump to a message.");
        }
        if kind == Panel::Share {
            body = body.child("Select a contact to share their name and number in a text message.");
        }
        if kind == Panel::Sticker {
            #[cfg(not(target_family = "wasm"))]
            {
                let sticker = entity.clone();
                body = body.child(
                    Button::new("pick-image")
                        .label("Choose image")
                        .disabled(s.busy)
                        .on_click(move |_, _, cx| sticker.update(cx, |a, cx| a.choose_sticker(cx))),
                );
            }
            if let Some(img) = s.image.clone() {
                body = body.child(gpui::img(img).size(px(180.)).self_center());
            }
        }
        for (ix, field) in s.fields.iter().enumerate() {
            if kind == Panel::Poll
                && ix > 3
                && s.fields[ix - 1].read(cx).value().trim().is_empty()
                && field.read(cx).value().trim().is_empty()
            {
                continue;
            }
            body = body.child(div().flex_shrink_0().child(Input::new(field)));
        }
        if kind == Panel::Poll {
            let multiple = s.multi;
            let change = entity.clone();
            body = body.child(
                Button::new("multi")
                    .ghost()
                    .label(if multiple {
                        "✓ Allow multiple answers"
                    } else {
                        "Allow multiple answers"
                    })
                    .on_click(move |_, _, cx| {
                        change.update(cx, |a, cx| {
                            if let Some(s) = a.sheet.as_mut() {
                                s.multi = !s.multi;
                            }
                            cx.notify();
                        })
                    }),
            );
        }
        if s.loading {
            body = body.child("Loading…");
        }
        if matches!(
            kind,
            Panel::Contacts
                | Panel::Group
                | Panel::CallPeople
                | Panel::CallFavorite
                | Panel::Share
                | Panel::Media
                | Panel::Vote
            | Panel::PollInfo
                | Panel::Profile
        ) {
            let q = s
                .fields
                .last()
                .map(|f| f.read(cx).value().trim().to_lowercase())
                .unwrap_or_default();
            let mut found = 0;
            for (ix, r) in s
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    (!matches!(kind, Panel::Share) || !r.detail.is_empty())
                        && (q.is_empty()
                            || r.name.to_lowercase().contains(&q)
                            || r.detail.to_lowercase().contains(&q))
                })
                .take(200)
            {
                found += 1;
                let hover = cx.theme().list_hover;
                let picked = s.selected.contains(&r.key);
                let row = r.clone();
                let select = entity.clone();
                let title = if picked {
                    format!("✓  {}", r.name)
                } else {
                    r.name.clone()
                };
                body = body.child(
                    div()
                        .id(("sheet-option", ix))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .rounded_lg()
                        .p_2()
                        .when(picked, |el| el.bg(cx.theme().list_active))
                        .hover(move |el| el.bg(hover))
                        .child(
                            crate::components::parts::one_line().child(crate::emoji::styled(title)),
                        )
                        .when(!r.detail.is_empty(), |el| {
                            el.child(
                                crate::components::parts::one_line()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(r.detail.clone()),
                            )
                        })
                        .on_click(move |_, w, cx| {
                            select.update(cx, |a, cx| a.select_panel_row(row.clone(), w, cx))
                        }),
                );
            }
            if found == 0 && !s.loading && s.error.is_empty() {
                body = body.child("No results");
            }
            if found == 200 {
                body = body.child("Refine your search to see more results.");
            }
        }
        let caption = match kind {
            Panel::Group => Some(format!("Create group ({})", s.selected.len())),
            Panel::Vote => Some("Submit vote".into()),
            Panel::CallNumber => Some("Continue".into()),
            Panel::Poll => Some("Send poll".into()),
            Panel::TextReply | Panel::Share | Panel::Event => Some("Send as text".into()),
            Panel::Sticker => Some("Send sticker".into()),
            _ => None,
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .w(px(440.).min(window.viewport_size().width - px(24.)))
            .max_h(window.viewport_size().height - px(48.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_lg().child(kind.title()))
                    .child(
                        Button::new("sheet-close")
                            .ghost()
                            .label("Close")
                            .disabled(s.busy)
                            .on_click(move |_, w, cx| {
                                close.update(cx, |a, cx| {
                                    a.dismiss_sheet(cx);
                                    a.root_focus.focus(w, cx);
                                    cx.notify();
                                })
                            }),
                    ),
            )
            .child(
                div()
                    .id(("sheet-body", s.serial as usize))
                    .max_h(
                        (window.viewport_size().height - px(260.))
                            .min(px(480.))
                            .max(px(100.)),
                    )
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            );
        if !s.error.is_empty() {
            card = card.child(div().text_color(cx.theme().danger).child(s.error.clone()));
        }
        if let Some(label) = caption {
            let label = if s.busy {
                "Working…".to_string()
            } else {
                label
            };
            card = card.child(
                Button::new("sheet-submit")
                    .primary()
                    .label(label)
                    .disabled(
                        s.busy
                            || !self.can_send()
                            || (kind == Panel::Sticker && s.sticker.is_none()),
                    )
                    .on_click(move |_, _, cx| submit.update(cx, |a, cx| a.submit_sheet(cx))),
            );
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .justify_center()
                .items_center()
                .bg(gpui::black().opacity(0.55))
                .child(card)
                .into_any_element(),
        )
    }
}
impl Sheet {
    fn request(&self, current: Option<&str>, cx: &App) -> Result<Req, String> {
        let values: Vec<_> = self
            .fields
            .iter()
            .map(|v| v.read(cx).value().trim().to_string())
            .collect();
        let target = || {
            self.target
                .clone()
                .filter(|t| Some(t.as_str()) == current)
                .ok_or("The conversation changed. Reopen this form.")
        };
        match self.kind {
            Panel::CallNumber => {
                let phone = values[0]
                    .trim_start_matches('+')
                    .replace([' ', '-', '(', ')'], "");
                if !(7..=15).contains(&phone.len())
                    || !phone.bytes().all(|b| b.is_ascii_digit())
                    || phone.starts_with('0')
                {
                    return Err("Enter a phone number with its country code.".into());
                }
                Ok(Req::CheckContact { phone })
            }
            Panel::Group if !values[0].is_empty() && !self.selected.is_empty() => {
                Ok(Req::CreateGroup {
                    subject: values[0].clone(),
                    participants: self.selected.iter().cloned().collect(),
                })
            }
            Panel::Group => Err("Enter a name and choose participants.".into()),
            Panel::Poll if !values[0].is_empty() => {
                let options = poll_options(&values[1..])?;
                Ok(Req::SendPoll {
                    to: target()?,
                    question: values[0].clone(),
                    selectable_count: if self.multi { options.len() as u32 } else { 1 },
                    options,
                })
            }
            Panel::Poll => Err("Enter a question.".into()),
            Panel::Vote if !self.selected.is_empty() && self.selected.len() <= self.limit => {
                Ok(Req::VotePoll {
                    chat_jid: target()?,
                    poll_id: self.poll_id.clone(),
                    selected_option_indices: self
                        .selected
                        .iter()
                        .filter_map(|v| v.parse().ok())
                        .collect(),
                })
            }
            Panel::Vote => Err("Choose an answer.".into()),
            Panel::Sticker => Ok(Req::SendSticker {
                to: target()?,
                file_path: String::new(),
            }),
            Panel::TextReply => Ok(Req::SendText {
                to: target()?,
                message: self.rows.first().ok_or("No reply selected")?.name.clone(),
                reply_to: Some(self.poll_id.clone()),
                mentions: Vec::new(),
                enqueue_only: false,
            }),
            Panel::Share | Panel::Event => {
                let message = if self.kind == Panel::Share {
                    let row = self
                        .rows
                        .iter()
                        .find(|r| self.selected.contains(&r.key))
                        .ok_or("Choose a contact.")?;
                    format!("{}\n{}", row.name, row.detail)
                } else {
                    if values[0].is_empty() || values[1].is_empty() {
                        return Err("Enter an event title and time.".into());
                    }
                    values.join("\n").trim().into()
                };
                Ok(Req::SendText {
                    to: target()?,
                    message,
                    reply_to: None,
                    mentions: Vec::new(),
                    enqueue_only: false,
                })
            }
            _ => Err("Unsupported action".into()),
        }
    }
}
#[cfg(not(target_family = "wasm"))]
fn make_sticker(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = image::image_dimensions(path).map_err(|e| e.to_string())?;
    if u64::from(w) * u64::from(h) > 32_000_000 {
        return Err("Choose an image under 32 megapixels.".into());
    }
    let image = reader.decode().map_err(|e| e.to_string())?;
    for edge in [480, 360, 256, 180, 128] {
        let mut canvas = image::RgbaImage::new(512, 512);
        let scaled = image.resize(edge, edge, image::imageops::FilterType::Triangle);
        image::imageops::overlay(
            &mut canvas,
            &scaled,
            ((512 - scaled.width()) / 2).into(),
            ((512 - scaled.height()) / 2).into(),
        );
        let mut bytes = std::io::Cursor::new(Vec::new());
        canvas
            .write_to(&mut bytes, image::ImageFormat::WebP)
            .map_err(|e| e.to_string())?;
        if bytes.position() <= 100 * 1024 {
            return Ok(bytes.into_inner());
        }
    }
    Err("Sticker is too large.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poll_validation() {
        assert!(poll_options(&["A".into(), " a ".into()]).is_err());
        assert_eq!(
            poll_options(&[" A ".into(), "".into(), "B".into()]).unwrap(),
            ["A", "B"]
        );
    }
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn sticker_dimensions() {
        let tmp = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
        image::RgbaImage::from_pixel(30, 60, image::Rgba([255, 20, 45, 255]))
            .save(tmp.path())
            .unwrap();
        let webp = make_sticker(tmp.path()).unwrap();
        assert!(webp.len() <= 102400);
        let img = image::load_from_memory(&webp).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (512, 512));
        assert_eq!(img.get_pixel(0, 0)[3], 0);
        assert_eq!(img.get_pixel(256, 256)[3], 255);
    }
}

#[derive(Default)]
pub(super) struct CallPage {
    pub open: bool,
    search: Option<Entity<InputState>>,
    history: Vec<rwhatsapp_ipc::wire::dto::CallEventDto>,
    loading: bool,
    synced_once: bool,
    error: Option<String>,
}
impl WhatsAppApp {
    fn open_calls_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_sheet(cx);
        if self.call_page.search.is_none() {
            let search =
                cx.new(|cx| InputState::new(window, cx).placeholder("Search name, number or call"));
            cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            self.call_page.search = Some(search);
        }
        self.call_page.open = true;
        if self.call_page.loading {
            cx.notify();
            return;
        }
        let Some(account) = self.client.as_ref().map(|c| c.account().get()) else {
            self.call_page.error = Some("Connect to load call history.".into());
            cx.notify();
            return;
        };
        let generation = self.document_state_generation;
        self.call_page.loading = true;
        self.call_page.error = None;
        let job = cx
            .background_spawn(async move { execute(account, Req::ListCalls { limit: 100 }, None) });
        cx.spawn(async move |app, cx| {
            let reply = job.await;
            let _ = app.update(cx, |app, cx| {
                if app.document_state_generation != generation {
                    return;
                }
                let page = &mut app.call_page;
                page.loading = false;
                match reply {
                    Ok(Res::Calls { calls }) => {
                        page.history = calls;
                        page.synced_once = true;
                        app.project_calls_into_chats(cx);
                    }
                    Err(error) => page.error = Some(error),
                    _ => page.error = Some("Call history was unavailable.".into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Background-fetch synced WhatsApp call history once on startup so call bubbles
    /// appear inside every conversation even before opening the Calls tab.
    pub(super) fn ensure_call_history_loaded(&mut self, cx: &mut Context<Self>) {
        if self.call_page.loading || self.call_page.synced_once {
            return;
        }
        let Some(account) = self.client.as_ref().map(|c| c.account().get()) else {
            return;
        };
        let generation = self.document_state_generation;
        self.call_page.loading = true;
        let job = cx
            .background_spawn(async move { execute(account, Req::ListCalls { limit: 200 }, None) });
        cx.spawn(async move |app, cx| {
            let reply = job.await;
            let _ = app.update(cx, |app, cx| {
                if app.document_state_generation != generation {
                    return;
                }
                app.call_page.loading = false;
                if let Ok(Res::Calls { calls }) = reply {
                    app.call_page.history = calls;
                    app.call_page.synced_once = true;
                    app.project_calls_into_chats(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Project synced WhatsApp calls into their matching conversations as 1:1 call bubbles.
    pub(super) fn project_calls_into_chats(&mut self, cx: &mut App) {
        if self.call_page.history.is_empty() {
            return;
        }
        let calls = self.call_page.history.clone();
        for call in calls {
            let Some(timestamp) = chrono::DateTime::from_timestamp_millis(call.timestamp_ms) else {
                continue;
            };
            let is_outgoing = call.caller_jid != call.chat_jid;
            let outcome = match call.outcome.as_str() {
                "connected" => {
                    rwhatsapp_core::CallOutcome::Completed(call.duration_seconds.unwrap_or(0))
                }
                "declined" => rwhatsapp_core::CallOutcome::Declined,
                _ => rwhatsapp_core::CallOutcome::Missed,
            };
            let record = rwhatsapp_core::CallRecord {
                is_video: call.is_video,
                is_outgoing,
                outcome,
            };
            let mut message = rwhatsapp_core::ChatMessage::new_incoming(
                format!("call-{}", call.id),
                call.chat_jid.clone(),
                String::new(),
            );
            message.timestamp = timestamp;
            message.is_from_me = is_outgoing;
            message.is_read = true;
            message.system = Some(rwhatsapp_core::SystemNotice::Call(record));
            self.add_message_to_chat(&call.chat_jid, message, cx);
        }
    }
    pub(super) fn leave_calls_page(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = std::mem::take(&mut self.call_page.open);
        if was_open {
            cx.notify();
        }
        was_open
    }
    pub fn calls_page_open(&self) -> bool {
        self.call_page.open
    }
    pub fn render_calls_workspace(&self, cx: &Context<Self>) -> gpui::AnyElement {
        use crate::components::{Avatar, ProductIcon, parts};
        use gpui_component::Icon;
        let entity = cx.entity();
        let add = entity.clone();
        let favorite = entity.clone();
        let start = entity.clone();
        let dial = entity.clone();
        let search = self.call_page.search.as_ref();
        let query = search
            .map(|s| s.read(cx).value().to_lowercase())
            .unwrap_or_default();
        let mut history = div()
            .id("call-history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .p_2()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Recent"),
            );
        let mut empty = true;
        for (index, call) in self.call_page.history.iter().enumerate() {
            let chat = self.chat_named(&call.chat_jid);
            let name = chat
                .map(|c| c.name.as_str())
                .unwrap_or_else(|| call.chat_jid.split('@').next().unwrap_or(""));
            if !name.to_lowercase().contains(&query)
                && !call.chat_jid.contains(&query)
                && !call.outcome.contains(&query)
            {
                continue;
            }
            empty = false;
            let voice = entity.clone();
            let jid = call.chat_jid.clone();
            let video = call.is_video;
            let time = chrono::DateTime::from_timestamp_millis(call.timestamp_ms)
                .map(|t| crate::utils::format_list_time(&t))
                .unwrap_or_default();
            let status = match call.outcome.as_str() {
                "missed" => "Missed",
                "declined" => "Declined",
                "cancelled" => "Cancelled",
                _ if call.caller_jid == call.chat_jid => "Incoming",
                _ => "Outgoing",
            };
            history = history.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_lg()
                    .p_2()
                    .child(
                        Avatar::new(call.chat_jid.clone(), name, px(46.))
                            .group(call.is_group)
                            .picture(
                                chat.and_then(|c| c.avatar_cache_key.clone()),
                                self.media_cache(),
                            )
                            .on(cx.theme().sidebar),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(parts::one_line().child(crate::emoji::styled(name.to_owned())))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_sm()
                                    .text_color(if status == "Missed" {
                                        cx.theme().danger
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .child(
                                        Icon::new(if video {
                                            ProductIcon::Video
                                        } else {
                                            ProductIcon::Phone
                                        })
                                        .size(px(14.)),
                                    )
                                    .child(status),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(time),
                    )
                    .when(!call.is_group, |el| {
                        el.child(
                            Button::new(("return-call", index))
                                .ghost()
                                .icon(ProductIcon::Calls)
                                .tooltip("Call back")
                                .disabled(!self.can_send())
                                .on_click(move |_, window, cx| {
                                    voice.update(cx, |app, cx| {
                                        app.review_call(jid.clone(), video, window, cx)
                                    })
                                }),
                        )
                    }),
            );
        }
        if let Some(error) = &self.call_page.error {
            history = history.child(div().p_2().child(error.clone()));
        } else if empty {
            history = history.child(div().p_2().text_color(cx.theme().muted_foreground).child(
                if self.call_page.loading {
                    "Loading calls…"
                } else {
                    "No recent calls"
                },
            ));
        }
        let favorites = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .px_2()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Favorites"),
            )
            .children(
                self.chats
                    .iter()
                    .filter(|c| c.jid.ends_with("@s.whatsapp.net") || c.jid.ends_with("@lid"))
                    .filter(|c| self.is_chat_favorite(&c.jid))
                    .filter(|c| c.name.to_lowercase().contains(&query))
                    .take(4)
                    .enumerate()
                    .map(|(ix, c)| {
                        let owner = entity.clone();
                        let jid = c.jid.clone();
                        Button::new(("favorite-call", ix))
                            .ghost()
                            .icon(ProductIcon::Calls)
                            .label(c.name.clone())
                            .on_click(move |_, w, cx| {
                                owner.update(cx, |a, cx| a.review_call(jid.clone(), false, w, cx))
                            })
                    }),
            )
            .child(
                Button::new("call-add-favorite")
                    .ghost()
                    .icon(ProductIcon::AddPerson)
                    .label("Add favorite")
                    .on_click(move |_, w, cx| {
                        favorite.update(cx, |a, cx| a.open_panel(Panel::CallFavorite, w, cx))
                    }),
            );
        use crate::theme::ActiveProductTheme as _;
        let metrics = cx.product().metrics;
        let sidebar = div()
            .flex()
            .flex_col()
            .w(metrics.sidebar_width())
            .max_w_full()
            .h_full()
            .pt(metrics.chat_list_top())
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_shrink_0()
                    .h(metrics.sidebar_header_height())
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(metrics.sidebar_gutter())
                    .child(
                        div()
                            .text_size(metrics.sidebar_title_size())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child("Calls"),
                    )
                    .child(
                        Button::new("new-call")
                            .custom(crate::components::parts::green_action(cx))
                            .bg(cx.theme().primary)
                            .child(
                                Icon::new(ProductIcon::Calls)
                                    .size(metrics.toolbar_glyph())
                                    .text_color(cx.theme().primary_foreground),
                            )
                            .size(px(34.))
                            .rounded_full()
                            .tooltip("Start call")
                            .cursor_pointer()
                            .on_click(move |_, w, cx| {
                                add.update(cx, |a, cx| a.open_panel(Panel::CallPeople, w, cx))
                            }),
                    ),
            )
            .children(search.map(|input| {
                div()
                    .flex_shrink_0()
                    .px(metrics.sidebar_gutter())
                    .pb(metrics.space_md())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(metrics.space_md())
                            .h(metrics.search_field_height())
                            .px(metrics.space_lg())
                            .rounded_full()
                            .bg(cx.theme().secondary)
                            .child(
                                Icon::new(ProductIcon::Search)
                                    .size(metrics.icon_small())
                                    .text_color(parts::subtle(cx)),
                            )
                            .child(div().flex_1().min_w_0().child(
                                Input::new(input).appearance(false).bordered(false).w_full(),
                            )),
                    )
            }))
            .child(div().px(metrics.sidebar_gutter()).pb_2().child(favorites))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(metrics.sidebar_gutter())
                    .flex()
                    .flex_col()
                    .child(history),
            );
        let main = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .bg(cx.theme().background)
            .child(
                div()
                    .m_4()
                    .max_w(px(420.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .gap_6()
                    .child(
                        div()
                            .rounded_xl()
                            .bg(cx.theme().sidebar)
                            .p_8()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .items_center()
                            .child(
                                Icon::new(ProductIcon::Calls)
                                    .size(px(60.))
                                    .text_color(cx.theme().primary),
                            )
                            .child(div().text_xl().child("Voice and video calling"))
                            .child(div().text_color(cx.theme().muted_foreground).child(
                                "Start a call with a contact or call back from your history.",
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                Button::new("start-call")
                                    .custom(crate::components::parts::green_action(cx))
                                    .icon(ProductIcon::Camera)
                                    .label("Start call")
                                    .on_click(move |_, w, cx| {
                                        start.update(cx, |a, cx| {
                                            a.open_panel(Panel::CallPeople, w, cx)
                                        })
                                    }),
                            )
                            .child(
                                Button::new("dial-number")
                                    .ghost()
                                    .icon(ProductIcon::Dialpad)
                                    .label("Call a number")
                                    .on_click(move |_, w, cx| {
                                        dial.update(cx, |a, cx| {
                                            a.open_panel(Panel::CallNumber, w, cx)
                                        })
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Your personal calls are end-to-end encrypted"),
                    ),
            );
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(sidebar)
            .child(main)
            .into_any_element()
    }

    fn review_call(
        &mut self,
        jid: String,
        video: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .chat_named(&jid)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| jid.split('@').next().unwrap_or("").into());
        self.open_panel(Panel::CallReview, window, cx);
        if let Some(sheet) = self.sheet.as_mut().filter(|s| s.kind == Panel::CallReview) {
            sheet.target = Some(jid);
            sheet.multi = video;
            sheet.rows.push(Row {
                key: String::new(),
                name,
                detail: String::new(),
                message: None,
            });
            cx.notify();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MediaTab {
    Photos,
    Docs,
    Links,
}

impl WhatsAppApp {
    fn load_gallery_thumbnails(&mut self, serial: u64, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet.as_ref() else {
            return;
        };
        let cache = self.media_cache();
        let inputs: Vec<_> = sheet
            .rows
            .iter()
            .filter_map(|row| {
                let id = row.message.as_ref()?;
                let media = self
                    .chat_named(&row.key)?
                    .messages
                    .iter()
                    .find(|m| &m.id == id)?
                    .media
                    .as_ref()?;
                if !matches!(
                    media.media_type,
                    rwhatsapp_core::MediaType::Image
                        | rwhatsapp_core::MediaType::Video
                        | rwhatsapp_core::MediaType::Sticker
                ) {
                    return None;
                }
                Some((
                    (row.key.clone(), id.clone()),
                    media.data.clone(),
                    media.preview_cache_key.clone(),
                    media.cache_key.clone(),
                ))
            })
            .take(120)
            .collect();
        cx.spawn(async move |app, cx| {
            for batch in inputs.chunks(12) {
                if !app
                    .update(cx, |a, _| {
                        a.sheet.as_ref().is_some_and(|s| s.serial == serial)
                    })
                    .unwrap_or(false)
                {
                    break;
                }
                let batch = batch.to_vec();
                let cache = cache.clone();
                let result = cx
                    .background_spawn(async move {
                        let mut images = Vec::new();
                        for (key, mut bytes, preview, original) in batch {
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
                            if bytes.len() > 4 * 1024 * 1024 {
                                continue;
                            }
                            let Ok(mut reader) =
                                image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
                                    .with_guessed_format()
                            else {
                                continue;
                            };
                            let mut limits = image::Limits::default();
                            limits.max_image_width = Some(4096);
                            limits.max_image_height = Some(4096);
                            limits.max_alloc = Some(64 * 1024 * 1024);
                            reader.limits(limits);
                            let Ok(img) = reader.decode() else { continue };
                            let mut thumb = std::io::Cursor::new(Vec::new());
                            if img
                                .thumbnail(224, 224)
                                .write_to(&mut thumb, image::ImageFormat::WebP)
                                .is_ok()
                            {
                                images.push((key, thumb.into_inner()));
                            }
                        }
                        images
                    })
                    .await;
                let _ = app.update(cx, |app, cx| {
                    let Some(sheet) = app.sheet.as_mut().filter(|s| s.serial == serial) else {
                        return;
                    };
                    for (key, bytes) in result {
                        sheet.thumbnails.insert(
                            key,
                            std::sync::Arc::new(gpui::Image::from_bytes(
                                gpui::ImageFormat::Webp,
                                bytes,
                            )),
                        );
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
    fn render_gallery(
        &self,
        sheet: &Sheet,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        use crate::components::{ProductIcon, parts};
        use gpui::StyledImage as _;
        use gpui_component::Icon;
        let entity = cx.entity();
        let close = entity.clone();
        let search = entity.clone();
        let query = if sheet.media_search {
            sheet.fields[0].read(cx).value().to_lowercase()
        } else {
            String::new()
        };
        let width = (window.viewport_size().width - px(72.)).min(px(1024.));
        let height = (window.viewport_size().height - px(100.)).min(px(840.));
        let columns = ((width / px(134.)).round() as usize).clamp(2, 7);
        let edge = (width - px(12.)) / columns as f32;
        let tabs = div().flex().gap_2().children(
            [
                (MediaTab::Photos, "Media"),
                (MediaTab::Docs, "Docs"),
                (MediaTab::Links, "Links"),
            ]
            .into_iter()
            .map(|(tab, label)| {
                let owner = entity.clone();
                Button::new(label)
                    .ghost()
                    .label(label)
                    .selected(sheet.media_tab == tab)
                    .on_click(move |_, _, cx| {
                        owner.update(cx, |a, cx| {
                            if let Some(s) = a.sheet.as_mut() {
                                s.media_tab = tab;
                                cx.notify();
                            }
                        })
                    })
            }),
        );
        let mut items = div()
            .id("gallery-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let mut results = Vec::new();
        for row in &sheet.rows {
            if !query.is_empty()
                && !row.name.to_lowercase().contains(&query)
                && !row.detail.to_lowercase().contains(&query)
            {
                continue;
            }
            let kind = row.detail.split(" · ").next().unwrap_or("");
            if match sheet.media_tab {
                MediaTab::Photos => !matches!(kind, "Image" | "Video" | "Sticker"),
                MediaTab::Docs => kind != "Document",
                MediaTab::Links => kind != "Link",
            } {
                continue;
            }
            results.push(row);
        }
        if results.is_empty() {
            items = items.child(
                div()
                    .p_4()
                    .text_color(cx.theme().muted_foreground)
                    .child("No matching items in loaded chats."),
            );
        }
        let columns = if sheet.media_tab == MediaTab::Photos {
            columns
        } else {
            1
        };
        for (line, chunk) in results.chunks(columns).take(100).enumerate() {
            items = items.child(div().flex().gap_0p5().mb_0p5().children(
                chunk.iter().enumerate().map(|(col, row)| {
                    let owner = entity.clone();
                    let selected = (*row).clone();
                    let tile = div()
                        .id(("gallery-item", line * columns + col))
                        .relative()
                        .cursor_pointer()
                        .overflow_hidden()
                        .bg(cx.theme().sidebar)
                        .on_click(move |_, window, cx| {
                            owner.update(cx, |a, cx| {
                                a.select_panel_row(selected.clone(), window, cx)
                            })
                        });
                    if sheet.media_tab == MediaTab::Photos {
                        let picture = row
                            .message
                            .as_ref()
                            .and_then(|id| sheet.thumbnails.get(&(row.key.clone(), id.clone())))
                            .cloned();
                        tile.size(edge)
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(if let Some(img) = picture {
                                gpui::img(img)
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover)
                                    .into_any_element()
                            } else {
                                Icon::new(ProductIcon::Gallery)
                                    .size(px(32.))
                                    .text_color(cx.theme().muted_foreground)
                                    .into_any_element()
                            })
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .w_full()
                                    .px_2()
                                    .py_1()
                                    .bg(gpui::black().opacity(0.6))
                                    .text_color(gpui::white())
                                    .child(
                                        parts::one_line()
                                            .child(crate::emoji::styled(row.name.clone())),
                                    ),
                            )
                    } else {
                        tile.w_full()
                            .p_3()
                            .child(parts::one_line().child(crate::emoji::styled(row.name.clone())))
                            .child(
                                parts::one_line()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(row.detail.clone()),
                            )
                    }
                }),
            ));
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::black().opacity(0.55))
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .w(width)
                    .h(height)
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(cx.theme().background)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .p_3()
                            .child(
                                div().child("Media").child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("Media from all chats"),
                                ),
                            )
                            .child(tabs)
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        Button::new("gallery-search")
                                            .ghost()
                                            .icon(ProductIcon::Search)
                                            .tooltip("Search media")
                                            .on_click(move |_, w, cx| {
                                                search.update(cx, |a, cx| {
                                                    if let Some(s) = a.sheet.as_mut() {
                                                        s.media_search = !s.media_search;
                                                        if s.media_search {
                                                            s.fields[0].update(cx, |input, cx| {
                                                                input.focus(w, cx)
                                                            });
                                                        }
                                                        cx.notify();
                                                    }
                                                })
                                            }),
                                    )
                                    .child(
                                        Button::new("gallery-close")
                                            .ghost()
                                            .icon(gpui_component::IconName::Close)
                                            .tooltip("Close")
                                            .accessibility_label("Close")
                                            .on_click(move |_, w, cx| {
                                                close.update(cx, |a, cx| {
                                                    a.dismiss_sheet(cx);
                                                    a.root_focus.focus(w, cx);
                                                    cx.notify();
                                                })
                                            }),
                                    ),
                            ),
                    )
                    .children(
                        sheet
                            .media_search
                            .then(|| div().px_3().pb_2().child(Input::new(&sheet.fields[0]))),
                    )
                    .child(items),
            )
            .into_any_element()
    }
}
