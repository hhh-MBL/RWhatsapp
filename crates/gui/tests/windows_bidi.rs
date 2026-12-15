#![cfg(target_os = "windows")]

use std::sync::Arc;

use anyhow::Result;
use gpui::{Font, TextRun, TextSystem, WindowTextSystem, px};

#[test]
fn hebrew_and_latin_runs_keep_direction_and_source_indices() -> Result<()> {
    let platform = gpui_platform::current_platform(true).text_system();
    let font = Font {
        family: "Segoe UI".into(),
        ..Default::default()
    };
    platform.font_id(&font)?;
    let text_system = WindowTextSystem::new(Arc::new(TextSystem::new(platform)));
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
            "{text}"
        );
        assert!(x('1') < x('2') && x('2') < x('3'), "{text}");
        assert!(
            shaped
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|glyph| glyph.position.x.as_f32())
                .is_sorted(),
            "{text}"
        );

        if text.starts_with("Hi") {
            assert!(x('i') < x('1') && x('3') < x('ם'), "{text}");
        } else if text.starts_with("123") {
            assert!(x('ש') < x('1'), "{text}");
        } else {
            assert!(x('3') < x('ם'), "{text}");
        }
        for glyph in shaped.runs.iter().flat_map(|run| &run.glyphs) {
            assert!(glyph.position.x >= px(-0.001), "{text}: {glyph:?}");
            assert!(
                glyph.position.x <= shaped.width + px(0.001),
                "{text}: {glyph:?}"
            );
        }
    }
    Ok(())
}
