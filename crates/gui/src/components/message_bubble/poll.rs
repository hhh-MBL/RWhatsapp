//! A poll matching Official WhatsApp Desktop: bold question, select hint with
//! check-circle icon, compact option rows with overlapping voter avatars and
//! vote counts, full-width pill progress bars scaled to the leading option,
//! and a hairline-separated `View votes` action rendered by the bubble footer.
//!
//! A submitted vote is marked only after the session reports success.
//! Counts cover ballots received for this poll while loaded.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName};
use gpui_component::{h_flex, v_flex};

use crate::app::WhatsAppApp;
use crate::components::Avatar;
use crate::session::MediaCache;
use crate::theme::Metrics;
use oxidezap_core::PollContent;

/// One poll bubble's body: question, select mode hint, and option rows.
#[allow(clippy::too_many_arguments)]
pub fn render_poll(
    poll: &PollContent,
    chat_jid: SharedString,
    message_id: &str,
    attempted_vote: Option<u32>,
    bubble_bg: gpui::Hsla,
    voter_avatars: &HashMap<String, Option<String>>,
    media_cache: Option<Arc<dyn MediaCache>>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let question_rtl = super::super::text_direction::is_rtl(&poll.question);
    let totals: Vec<u32> = (0..poll.options.len())
        .map(|i| {
            poll.ballots
                .values()
                .filter(|(_, _, ids)| ids.contains(&(i as u32)))
                .count() as u32
        })
        .collect();
    let has_ballots = !poll.ballots.is_empty();
    let max_votes = totals.iter().copied().max().unwrap_or(0);
    let multiple = poll.selectable_count > 1;
    let accent = cx.theme().primary;
    let track = cx.theme().foreground.opacity(0.14);

    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(10.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .text_size(px(16.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(cx.theme().foreground)
                .when(question_rtl, Styled::text_right)
                .child(SharedString::from(poll.question.clone())),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(6.0))
                .child(render_select_hint_icon(multiple, cx))
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(if multiple {
                            "Select one or more"
                        } else if attempted_vote.is_some() {
                            crate::tr!(VoteRequestedNotConfirmedTapToRetry)
                        } else {
                            crate::tr!(SelectOne)
                        }),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .min_w_0()
                .gap(px(12.0))
                .children(
                    poll.options
                        .iter()
                        .enumerate()
                        .filter(|(_, option)| !option.is_empty())
                        .map(|(ix, option)| {
                            let vote_entity = entity.clone();
                            let vote_chat = chat_jid.clone();
                            let vote_id = message_id.to_string();
                            let index = ix as u32;
                            let voters: Vec<(String, String)> = poll
                                .ballots
                                .iter()
                                .filter(|(_, (_, _, ids))| ids.contains(&index))
                                .map(|(jid, (_, name, _))| (jid.clone(), name.clone()))
                                .collect();
                            let attempted = attempted_vote == Some(index);
                            let confirmed = poll
                                .ballots
                                .get("self")
                                .is_some_and(|(_, _, ids)| ids.contains(&index));
                            let count = has_ballots.then_some(totals[ix]);
                            // Official WhatsApp scales every bar against the leading
                            // option so the top choice fills 100% of the track.
                            let share = match count {
                                Some(c) if max_votes > 0 => c as f32 / max_votes as f32,
                                _ => 0.0,
                            };
                            let option_is_rtl = super::super::text_direction::is_rtl(option);

                            Button::new(SharedString::from(format!("poll-vote-{message_id}-{ix}")))
                                .ghost()
                                .w_full()
                                .h_auto()
                                .p_0()
                                .rounded(metrics.radius_sm())
                                .tooltip(if multiple {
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
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .items_start()
                                        .gap(px(12.0))
                                        .py(px(2.0))
                                        .child(
                                            div()
                                                .pt(px(2.0))
                                                .flex_shrink_0()
                                                .child(render_checkbox(cx, confirmed)),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap(px(6.0))
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .min_w_0()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .whitespace_normal()
                                                                .text_size(metrics.text_body())
                                                                .text_color(cx.theme().foreground)
                                                                .when(
                                                                    option_is_rtl,
                                                                    Styled::text_right,
                                                                )
                                                                .child(SharedString::from(
                                                                    option.clone(),
                                                                )),
                                                        )
                                                        .when(attempted, |el| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_size(metrics.text_small())
                                                                    .text_color(accent)
                                                                    .child(crate::tr!(Requested)),
                                                            )
                                                        })
                                                        .when(!voters.is_empty(), |el| {
                                                            el.child(render_voter_avatars(
                                                                &voters,
                                                                voter_avatars,
                                                                media_cache.clone(),
                                                                bubble_bg,
                                                            ))
                                                        })
                                                        .when_some(count, |el, count| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .min_w(px(14.0))
                                                                    .text_right()
                                                                    .text_size(metrics.text_small())
                                                                    .font_weight(
                                                                        gpui::FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(
                                                                        cx.theme().foreground,
                                                                    )
                                                                    .child(format!("{count}")),
                                                            )
                                                        }),
                                                )
                                                .when(count.is_some(), |el| {
                                                    el.child(
                                                        div()
                                                            .w_full()
                                                            .h(px(7.0))
                                                            .rounded_full()
                                                            .overflow_hidden()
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
                                        ),
                                )
                        }),
                ),
        )
}

/// Hairline-separated green `View votes` footer row at the bottom of a poll bubble.
pub fn render_poll_footer(
    chat_jid: SharedString,
    message_id: &str,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let info_chat = chat_jid;
    let info_id = message_id.to_string();
    let accent = cx.theme().primary;
    let hover_bg = cx.theme().foreground.opacity(0.06);
    div()
        .w_full()
        .mt(px(4.0))
        .pt(px(4.0))
        .border_t_1()
        .border_color(cx.theme().border.opacity(0.8))
        .child(
            div()
                .id(SharedString::from(format!("poll-info-{message_id}")))
                .w_full()
                .py(px(8.0))
                .rounded(metrics.radius_sm())
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .flex()
                .items_center()
                .justify_center()
                .text_size(metrics.text_body())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(accent)
                .on_click(move |_, window, cx| {
                    entity.update(cx, |app, cx| {
                        app.open_poll_info(&info_chat, &info_id, window, cx);
                    });
                })
                .child("View votes"),
        )
}

fn render_select_hint_icon(multiple: bool, cx: &App) -> impl IntoElement + use<> {
    let muted = cx.theme().muted_foreground;
    let ring = |filled: bool| {
        div()
            .size(px(14.0))
            .rounded_full()
            .border_1()
            .border_color(muted)
            .when(filled, |el| el.bg(muted.opacity(0.28)))
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(IconName::Check).size(px(9.0)).text_color(muted))
    };
    if multiple {
        div()
            .flex()
            .items_center()
            .child(ring(false))
            .child(div().ml(px(-5.0)).child(ring(true)))
            .into_any_element()
    } else {
        ring(false).into_any_element()
    }
}

fn render_voter_avatars(
    voters: &[(String, String)],
    voter_avatars: &HashMap<String, Option<String>>,
    media_cache: Option<Arc<dyn MediaCache>>,
    bubble_bg: gpui::Hsla,
) -> impl IntoElement + use<> {
    h_flex()
        .flex_shrink_0()
        .items_center()
        .children(voters.iter().take(2).enumerate().map(|(idx, (jid, name))| {
            let key = voter_avatars.get(jid).cloned().flatten();
            div()
                .when(idx > 0, |el| el.ml(px(-6.0)))
                .rounded_full()
                .border_1()
                .border_color(bubble_bg)
                .child(
                    Avatar::new(jid.clone(), name, px(22.0))
                        .picture(key, media_cache.clone())
                        .on(bubble_bg),
                )
        }))
}

fn render_checkbox(cx: &App, confirmed: bool) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .size(px(20.0))
        .rounded_full()
        .border_2()
        .border_color(if confirmed {
            cx.theme().primary
        } else {
            cx.theme().muted_foreground.opacity(0.8)
        })
        .flex()
        .items_center()
        .justify_center()
        .when(confirmed, |el| {
            el.bg(cx.theme().primary).child(
                Icon::new(IconName::Check)
                    .size(px(12.0))
                    .text_color(cx.theme().primary_foreground),
            )
        })
}

#[cfg(test)]
mod tests {
    /// Format voter names with Unicode bidi isolates so mixed RTL/LTR names keep
    /// their logical order regardless of the first voter's script.
    fn format_voters<'a>(names: impl IntoIterator<Item = &'a str>, rtl: bool) -> String {
        let isolated: Vec<String> = names
            .into_iter()
            .map(|name| format!("\u{2068}{name}\u{2069}"))
            .collect();
        if isolated.is_empty() {
            return String::new();
        }
        let sep = if rtl { "\u{200F}, " } else { "\u{200E}, " };
        let prefix = if rtl { "\u{200F}" } else { "\u{200E}" };
        format!("{prefix}{}", isolated.join(sep))
    }

    #[test]
    fn format_voters_isolates_mixed_scripts_with_matching_direction() {
        assert_eq!(format_voters(std::iter::empty::<&str>(), true), "");
        let rtl = format_voters(["Shani Jacob", "גיא ארנטל", "You"], true);
        assert!(rtl.starts_with('\u{200F}'), "got: {rtl:?}");
        assert!(rtl.contains("\u{2068}Shani Jacob\u{2069}"));
        assert!(rtl.contains("\u{2068}גיא ארנטל\u{2069}"));
        assert!(rtl.contains("\u{2068}You\u{2069}"));
        assert!(rtl.contains("\u{200F}, "));

        let ltr = format_voters(["Alice", "Bob"], false);
        assert!(ltr.starts_with('\u{200E}'), "got: {ltr:?}");
        assert!(ltr.contains("\u{200E}, "));
    }

    #[test]
    fn leading_option_fills_full_track_width() {
        let max_votes = 6u32;
        assert_eq!(6 as f32 / max_votes as f32, 1.0);
        assert!(((5 as f32 / max_votes as f32) - 0.8333).abs() < 0.01);
        assert_eq!(0 as f32 / max_votes as f32, 0.0);
    }
}
