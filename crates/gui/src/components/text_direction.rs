use unicode_bidi::{BidiClass, bidi_class};

/// Returns `true` when the first strong directional character in `text` is
/// right-to-left (Hebrew, Arabic, Syriac, etc.), matching HTML `dir="auto"`
/// (UAX #9 rule P2/P3).
pub(crate) fn is_rtl(text: &str) -> bool {
    let first_strong = text
        .chars()
        .map(bidi_class)
        .find(|class| matches!(class, BidiClass::L | BidiClass::R | BidiClass::AL));
    matches!(first_strong, Some(BidiClass::R | BidiClass::AL))
}

/// Returns `true` when the active OS keyboard layout is an RTL script
/// (Hebrew, Arabic, Persian, Urdu).
#[cfg(target_os = "windows")]
pub(crate) fn keyboard_is_rtl() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyboardLayout(id_thread: u32) -> isize;
    }
    let hkl = unsafe { GetKeyboardLayout(0) } as usize;
    let primary_lang = (hkl & 0xFFFF) & 0x03FF;
    matches!(primary_lang, 0x01 | 0x0D | 0x20 | 0x29)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn keyboard_is_rtl() -> bool {
    false
}

/// Direction for an interactive text composer: follows the first strong
/// directional character when present, and falls back to the active OS
/// keyboard layout when empty or containing only neutral characters
/// (spaces, digits, punctuation).
pub(crate) fn is_rtl_with_keyboard(text: &str) -> bool {
    let first_strong = text
        .chars()
        .map(bidi_class)
        .find(|class| matches!(class, BidiClass::L | BidiClass::R | BidiClass::AL));
    match first_strong {
        Some(BidiClass::R | BidiClass::AL) => true,
        Some(BidiClass::L) => false,
        _ => keyboard_is_rtl(),
    }
}

#[cfg(test)]
mod tests {
    use super::is_rtl;

    #[test]
    fn first_strong_character_sets_alignment() {
        assert!(is_rtl("שלום עולם"));
        assert!(is_rtl("123: שלום RWhatsapp"));
        assert!(is_rtl("👋 שלום!"));
        assert!(is_rtl("مرحبا بالعالم"));
        assert!(!is_rtl("123: RWhatsapp שלום"));
        assert!(!is_rtl("Hello שלום"));
        assert!(!is_rtl("123 :)"));
        assert!(!is_rtl(""));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_directwrite_hebrew_shaping_wrapping_and_caret() {
        use std::sync::Arc;
        use gpui::{Font, TextRun, TextSystem, WindowTextSystem, px};

        let platform = gpui_platform::current_platform(false).text_system();
        let font = Font {
            family: "Segoe UI".into(),
            ..Default::default()
        };
        platform.font_id(&font).expect("Segoe UI font available");
        let text_system = WindowTextSystem::new(Arc::new(TextSystem::new(platform)));

        // 1. Single-line mixed Hebrew + Latin + digits shaping & bounds.
        for text in ["שלום 123", "123 שלום", "Hi שלום 123"] {
            let shaped = text_system.shape_line(
                text.into(),
                px(18.0),
                &[TextRun {
                    len: text.len(),
                    font: font.clone(),
                    ..Default::default()
                }],
                None,
            );
            let x = |needle: char| {
                let index = text.find(needle).unwrap();
                shaped
                    .runs
                    .iter()
                    .flat_map(|run| &run.glyphs)
                    .find(|glyph| glyph.index == index)
                    .unwrap()
                    .position
                    .x
            };
            assert!(
                x('ש') > x('ל') && x('ל') > x('ו') && x('ו') > x('ם'),
                "{text}: runs={:?}",
                shaped.runs
            );
            assert!(x('1') < x('2') && x('2') < x('3'), "{text}");
            for glyph in shaped.runs.iter().flat_map(|run| &run.glyphs) {
                assert!(glyph.position.x >= px(-0.001), "{text}: {glyph:?}");
                assert!(glyph.position.x <= shaped.width + px(0.001), "{text}: {glyph:?}");
            }
        }

        // 2. Single-line Hebrew caret movement: logical forward moves visually left.
        let phrase = "שלום עולם";
        let shaped = text_system.shape_line(
            phrase.into(),
            px(18.0),
            &[TextRun {
                len: phrase.len(),
                font: font.clone(),
                ..Default::default()
            }],
            None,
        );
        let x0 = shaped.x_for_index(0);
        let x_lamed = shaped.x_for_index(phrase.find('ל').unwrap());
        let x_end = shaped.x_for_index(phrase.len());
        assert!(
            x0 > x_lamed && x_lamed > x_end,
            "expected RTL caret to step right-to-left: x0={x0:?}, x_lamed={x_lamed:?}, x_end={x_end:?}"
        );
        assert!(x0 >= shaped.width - px(2.0), "x0={x0:?}, width={:?}", shaped.width);
        assert!(x_end <= px(2.0), "x_end={x_end:?}");

        // 3. Multi-line wrapped Hebrew paragraph: lines must read top-to-bottom logically!
        let paragraph = "שלום עולם מה נשמע היום הכל טוב תודה רבה";
        let wrapped = text_system
            .shape_text(
                paragraph.into(),
                px(16.0),
                &[TextRun {
                    len: paragraph.len(),
                    font: font.clone(),
                    ..Default::default()
                }],
                Some(px(130.0)),
                None,
            )
            .expect("shape_text succeeded");
        assert_eq!(wrapped.len(), 1);
        let line = &wrapped[0];
        let boundaries = &line.wrap_boundaries;
        assert!(
            !boundaries.is_empty(),
            "expected Hebrew paragraph to wrap into multiple lines"
        );

        let mut seg_min_max: Vec<(usize, usize)> = Vec::new();
        let mut cur_min = usize::MAX;
        let mut cur_max = 0usize;
        let mut next_wb = 0usize;
        for (run_ix, run) in line.unwrapped_layout.runs.iter().enumerate() {
            for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                if boundaries.get(next_wb).is_some_and(|wb| wb.run_ix == run_ix && wb.glyph_ix == glyph_ix) {
                    seg_min_max.push((cur_min, cur_max));
                    cur_min = usize::MAX;
                    cur_max = 0;
                    next_wb += 1;
                }
                cur_min = cur_min.min(glyph.index);
                cur_max = cur_max.max(glyph.index);
            }
        }
        seg_min_max.push((cur_min, cur_max));
        assert!(seg_min_max.len() >= 2);
        for pair in seg_min_max.windows(2) {
            assert!(
                pair[0].1 < pair[1].0,
                "wrapped Hebrew lines must be in top-to-bottom logical order, got {seg_min_max:?}"
            );
        }

        // Caret on wrapped Hebrew paragraph: index 0 on line 0 (right edge), end on last line (left edge).
        let pos_start = line.position_for_index(0, px(22.0)).unwrap();
        let pos_end = line.position_for_index(paragraph.len(), px(22.0)).unwrap();
        assert_eq!(pos_start.y, px(0.0));
        assert!(pos_start.x > px(20.0), "pos_start={pos_start:?}");
        assert!(pos_end.y >= px(22.0), "pos_end={pos_end:?}");
        assert!(pos_end.x <= px(2.0), "pos_end={pos_end:?}");

        // 4. Verify Unicode bidi isolates / directional marks shape with no missing glyphs (id == 0)
        // and preserve logical order of mixed Hebrew + English voter/member lists.
        let mixed = "\u{200F}\u{2068}Shani Jacob\u{2069}\u{200F}, \u{2068}גיא ארנטל\u{2069}\u{200F}, \u{2068}You\u{2069}";
        let shaped_mixed = text_system.shape_line(
            mixed.into(),
            px(13.0),
            &[TextRun {
                len: mixed.len(),
                font: font.clone(),
                ..Default::default()
            }],
            None,
        );
        for glyph in shaped_mixed.runs.iter().flat_map(|run| &run.glyphs) {
            assert_ne!(
                glyph.id.0, 0,
                "bidi control character or glyph rendered as missing-glyph box: {glyph:?} in {mixed:?}"
            );
        }
        let first_x = |needle: &str| {
            let idx = mixed.find(needle).unwrap();
            shaped_mixed
                .runs
                .iter()
                .flat_map(|r| &r.glyphs)
                .find(|g| g.index == idx)
                .unwrap()
                .position
                .x
        };
        assert!(
            first_x("Shani") > first_x("גיא") && first_x("גיא") > first_x("You"),
            "expected RTL logical order Shani > גיא > You, got Shani={:?}, גיא={:?}, You={:?}",
            first_x("Shani"),
            first_x("גיא"),
            first_x("You")
        );
    }
}
