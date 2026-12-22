//! Linux desktops match a window to its launcher by this ID. X11 also accepts
//! icon pixels directly; Wayland obtains the icon from the installed launcher.

pub const APP_ID: &str = "org.rwhatsapp.client.local";

pub fn apply(options: &mut gpui::WindowOptions, cx: &gpui::App) {
    options.app_id = Some(APP_ID.to_owned());
    imp::apply(options, cx);
}

#[cfg(target_os = "windows")]
pub fn sync_caption(window: &mut gpui::Window, cx: &mut gpui::App) {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };

    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let palette = &cx.global::<crate::theme::ProductTheme>().palette;
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, palette.background),
        (DWMWA_TEXT_COLOR, palette.foreground),
    ] {
        let color_ref = (color.0 << 16 & 0xff0000) | (color.0 & 0x00ff00) | (color.0 >> 16 & 0xff);
        // The window owns this HWND. DWM copies the four-byte COLORREF.
        // Windows versions that lack the attributes keep the system caption.
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                attribute as u32,
                (&raw const color_ref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub(super) fn apply(options: &mut gpui::WindowOptions, cx: &gpui::App) {
        if let Ok(id) = std::env::var("FLATPAK_ID") {
            options.app_id = Some(id);
        }
        match icon(cx) {
            Ok(icon) => options.icon = Some(std::sync::Arc::new(icon)),
            Err(error) => log::warn!("could not load the window icon: {error}"),
        }
    }

    fn icon(_: &gpui::App) -> anyhow::Result<image::RgbaImage> {
        Ok(image::load_from_memory(include_bytes!(
            "../../../../packaging/linux/org.rwhatsapp.client.local.png"
        ))?
        .to_rgba8())
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    pub(super) fn apply(_: &mut gpui::WindowOptions, _: &gpui::App) {}
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[gpui::test]
    fn linux_window_has_the_launcher_id_and_straight_rgba_icon(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut options = gpui::WindowOptions::default();
            super::apply(&mut options, cx);
            assert_eq!(
                options.app_id.as_deref(),
                Some(
                    std::env::var("FLATPAK_ID")
                        .as_deref()
                        .unwrap_or(super::APP_ID)
                )
            );
            let icon = options
                .icon
                .expect("organization PNG produces a window icon");
            assert_eq!(icon.dimensions(), (460, 460));
            assert_eq!(icon.get_pixel(0, 0).0, [0, 0, 0, 0]);
            assert_eq!(icon.get_pixel(230, 230).0, [234, 55, 9, 255]);
        });
    }
}
