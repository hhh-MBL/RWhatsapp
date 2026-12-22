//! Recent call records from the companion history and app-state snapshot.

use super::{Task, WhatsAppClient};
use rwhatsapp_wire::dto::CallEventDto;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use whatsapp_rust::{
    AppStateResyncMode, WAPatchName,
    wacore::types::events::{Event, EventHandler, EventInterest, EventKind},
    wacore_binary::{Jid, JidExt as _},
    waproto::whatsapp::{CallLogRecord, call_log_record::CallResult},
};

const CAPACITY: usize = 300;
#[derive(Default)]
pub(super) struct CallSync {
    entries: Mutex<HashMap<String, CallEventDto>>,
    loaded: tokio::sync::Mutex<bool>,
}

impl EventHandler for CallSync {
    fn interest(&self) -> EventInterest {
        EventInterest::of(&[EventKind::CallLogSync, EventKind::CallLogHistory])
    }
    fn handle_event(&self, event: Arc<Event>) {
        let call = match &*event {
            Event::CallLogSync(e) => project(&e.record, &e.call_id, &e.call_creator_jid, e.from_me),
            Event::CallLogHistory(e) => {
                e.call_creator_jid
                    .as_ref()
                    .zip(e.from_me)
                    .and_then(|(creator, from_me)| {
                        project(&e.record, e.record.call_id.as_deref()?, creator, from_me)
                    })
            }
            _ => None,
        };
        let Some(call) = call else { return };
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.insert(call.id.clone(), call);
        if entries.len() > CAPACITY {
            if let Some(key) = entries
                .values()
                .min_by_key(|e| e.timestamp_ms)
                .map(|e| e.id.clone())
            {
                entries.remove(&key);
            }
        }
    }
}
fn project(record: &CallLogRecord, id: &str, creator: &Jid, from_me: bool) -> Option<CallEventDto> {
    if id.is_empty() {
        return None;
    }
    let caller_jid = creator.to_non_ad_string();
    let group = record
        .group_jid
        .as_deref()
        .and_then(|s| s.parse::<Jid>().ok())
        .filter(|j| j.is_group());
    let peer = if group.is_some() {
        group.clone()
    } else if from_me {
        record
            .participants
            .iter()
            .filter_map(|p| p.user_jid.as_deref()?.parse::<Jid>().ok())
            .find(|j| j.to_non_ad_string() != caller_jid)
    } else {
        Some(creator.clone())
    }?;
    let timestamp_ms = record.start_time?.checked_mul(1_000)?;
    if whatsapp_rust::wacore::time::from_secs(record.start_time?).is_none() || timestamp_ms <= 0 {
        return None;
    }
    let outcome = match record.call_result? {
        CallResult::CONNECTED | CallResult::ACCEPTEDELSEWHERE => "connected",
        CallResult::REJECTED => "declined",
        CallResult::MISSED => "missed",
        CallResult::CANCELLED
        | CallResult::FAILED
        | CallResult::ABANDONED
        | CallResult::UNAVAILABLE => "cancelled",
        _ => return None,
    };
    Some(CallEventDto {
        id: id.into(),
        chat_jid: peer.to_non_ad_string(),
        caller_jid,
        timestamp_ms,
        is_video: record.is_video.unwrap_or_default(),
        is_group: group.is_some(),
        duration_seconds: if outcome == "connected" {
            record.duration.and_then(|v| u32::try_from(v).ok())
        } else {
            None
        },
        outcome: outcome.into(),
    })
}
impl WhatsAppClient {
    pub fn synced_calls(
        &self,
        local: Vec<CallEventDto>,
        limit: usize,
    ) -> Task<Result<Vec<CallEventDto>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let live = session.lock().await.clone().ok_or("no session yet")?;
            let sync = &live.call_sync;
            let mut loaded = sync.loaded.lock().await;
            let failed = if *loaded {
                None
            } else {
                match live
                    .client
                    .resync_app_state([WAPatchName::Regular], AppStateResyncMode::Snapshot)
                    .await
                {
                    Ok(report) if report.synced.contains(&WAPatchName::Regular) => {
                        *loaded = true;
                        None
                    }
                    Ok(_) => Some("WhatsApp did not provide a call history snapshot.".to_string()),
                    Err(error) => Some(error.to_string()),
                }
            };
            let entries = sync.entries.lock().unwrap_or_else(|e| e.into_inner());
            let mut calls: HashMap<_, _> = local.into_iter().map(|e| (e.id.clone(), e)).collect();
            calls.extend(entries.iter().map(|(id, e)| (id.clone(), e.clone())));
            if calls.is_empty() {
                if let Some(error) = failed {
                    return Err(error);
                }
            }
            let mut calls: Vec<_> = calls.into_values().collect();
            calls.sort_unstable_by(|a, b| {
                b.timestamp_ms
                    .cmp(&a.timestamp_ms)
                    .then_with(|| b.id.cmp(&a.id))
            });
            calls.truncate(limit.clamp(1, CAPACITY));
            Ok(calls)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outgoing_history_uses_participant_and_call_time() {
        let creator: Jid = "15550000001@s.whatsapp.net".parse().unwrap();
        let mut record = CallLogRecord::default();
        record.call_result = Some(CallResult::CONNECTED);
        record.start_time = Some(1_700_000_000);
        record.duration = Some(14);
        let mut participant =
            whatsapp_rust::waproto::whatsapp::call_log_record::ParticipantInfo::default();
        participant.user_jid = Some("15550000002@s.whatsapp.net".into());
        record.participants.push(participant);
        let call = project(&record, "test", &creator, true).unwrap();
        assert_eq!(call.chat_jid, "15550000002@s.whatsapp.net");
        assert_eq!(call.timestamp_ms, 1_700_000_000_000);
        assert_eq!(call.duration_seconds, Some(14));
        assert_eq!(call.outcome, "connected");
    }
}
