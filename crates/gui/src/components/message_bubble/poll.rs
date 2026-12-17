//! A poll in the WhatsApp Web shape: the question, how many options a vote
//! takes, and one full-width row per option with its share of the count.
//!
//! A submitted vote is marked only after the session reports success.
//! Counts cover ballots received for this poll while loaded.

use gpui::{
    App, Entity, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::{ActiveTheme as _, Sizable as _};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{h_flex, v_flex};

use crate::app::WhatsAppApp;
use crate::theme::Metrics;
use oxidezap_core::PollContent;

/// A poll and its options, each one a vote for that option.
///
#[allow(clippy::too_many_arguments)]
pub fn render_poll(
    poll: &PollContent,
    chat_jid: SharedString,
    message_id: &str,
    attempted_vote: Option<u32>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let totals: Vec<u32> = (0..poll.options.len())
        .map(|i| {
            poll.ballots
                .values()
                .filter(|(_, _, ids)| ids.contains(&(i as u32)))
                .count() as u32
        })
        .collect();
    let counts = (!poll.ballots.is_empty()).then_some(totals.as_slice());
    let total: u32 = counts.map(|c| c.iter().sum()).unwrap_or(0);
    v_flex()
        .w_full()
        .gap(metrics.space_xs())
        .child(
            div()
                .text_size(metrics.text_body())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .when(
                    super::super::text_direction::is_rtl(&poll.question),
                    Styled::text_right,
                )
                .child(SharedString::from(poll.question.clone())),
        )
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(if poll.selectable_count > 1 {
                    "Choose multiple answers"
                } else if attempted_vote.is_some() {
                    crate::tr!(VoteRequestedNotConfirmedTapToRetry)
                } else {
                    crate::tr!(SelectOne)
                }),
        )
        .children(
            poll.options
                .iter()
                .enumerate()
                // Unnamed raw options keep their index (see `PollContent`)
                // but draw nothing to tap: there is no name to show and no
                // ballot to cast for them.
                .filter(|(_, option)| !option.is_empty())
                .map(|(ix, option)| {
                    let vote_entity = entity.clone();
                    let vote_chat = chat_jid.clone();
                    let vote_id = message_id.to_string();
                    let index = ix as u32;
                    let multiple = poll.selectable_count > 1;
                    let voters = poll
                        .ballots
                        .values()
                        .filter(|(_, _, ids)| ids.contains(&index))
                        .map(|(_, name, _)| name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let attempted = attempted_vote == Some(index);
                    let confirmed = poll
                        .ballots
                        .get("self")
                        .is_some_and(|(_, _, ids)| ids.contains(&index));
                    let count = counts.and_then(|c| c.get(ix).copied());
                    // A share of the total, or nothing when nobody counted: a bar at
                    // zero for an uncounted poll reads as "nobody voted", which is a
                    // claim rather than an absence.
                    let share = match (count, total) {
                        (Some(count), total) if total > 0 => count as f32 / total as f32,
                        _ => 0.0,
                    };
                    let accent = cx.theme().primary;
                    let track = cx.theme().secondary;
                    Button::new(SharedString::from(format!("poll-vote-{message_id}-{ix}")))
                        .ghost()
                        .w_full()
                        .tooltip(if poll.selectable_count > 1 {
                            "Choose answers and review before submitting".to_string()
                        } else {
                            crate::tr!(vote_for, option)
                        })
                        .on_click(move |_, window, cx| {
                            vote_entity.update(cx, |app, cx| {
                                if multiple {
                                    app.open_ballot(&vote_chat, &vote_id, index, window, cx);
                                } else {
                                    app.vote_poll(&vote_chat, &vote_id, index, cx);
                                }
                            });
                        })
                        .child(
                            v_flex()
                                .w_full()
                                .gap(metrics.space_xs())
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap(metrics.space_sm())
                                        .child(render_radio(metrics, cx, confirmed))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(metrics.text_body())
                                                .text_color(cx.theme().foreground)
                                                .when(
                                                    super::super::text_direction::is_rtl(option),
                                                    Styled::text_right,
                                                )
                                                .child(SharedString::from(option.clone())),
                                        )
                                        .children(attempted.then(|| {
                                            div()
                                                .flex_shrink_0()
                                                .text_size(metrics.text_small())
                                                .text_color(cx.theme().primary)
                                                .child(crate::tr!(Requested))
                                        }))
                                        .children(count.map(|count| {
                                            div()
                                                .flex_shrink_0()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_size(metrics.text_small())
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!("{count}"))
                                        })),
                                )
                                .when(!voters.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(metrics.text_small())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(voters),
                                    )
                                })
                                .when(count.is_some(), |el| {
                                    el.child(
                                        div()
                                            .w_full()
                                            .h(metrics.bar_thin())
                                            .rounded_full()
                                            .bg(track)
                                            .child(
                                                div()
                                                    .h_full()
                                                    .rounded_full()
                                                    .bg(accent)
                                                    .w(gpui::relative(share)),
                                            ),
                                    )
                                }),
                        )
                }),
        )
        .child({
            let info_entity = entity.clone();
            let info_chat = chat_jid.clone();
            let info_id = message_id.to_string();
            let label = if total > 0 {
                format!("View votes ({total})")
            } else {
                "View votes".to_string()
            };
            div()
                .w_full()
                .pt(metrics.space_xs())
                .border_t_1()
                .border_color(cx.theme().border.opacity(0.4))
                .child(
                    Button::new(SharedString::from(format!("poll-info-{message_id}")))
                        .ghost()
                        .xsmall()
                        .w_full()
                        .label(label)
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            info_entity.update(cx, |app, cx| {
                                app.open_poll_info(&info_chat, &info_id, window, cx);
                            });
                        }),
                )
        })
}

fn render_radio(metrics: Metrics, cx: &App, confirmed: bool) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .w(metrics.icon_small())
        .h(metrics.icon_small())
        .rounded_full()
        .border_1()
        .border_color(cx.theme().muted_foreground)
        .when(confirmed, |el| el.bg(cx.theme().primary))
}
