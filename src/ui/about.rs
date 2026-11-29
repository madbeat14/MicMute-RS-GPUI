//! About window (port of the Tauri `about.html`).
//!
//! Created lazily the first time the tray "About" item is used, then reused:
//! the title-bar X only hides it.

use gpui_kit::component::{
    ActiveTheme as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::*;

use crate::ui::settings::apply_system_theme;
use crate::win32;

const REPO_URL: &str = "https://github.com/madbeat14/MicMute-RS-Tauri";

struct AboutView {
    _activation: Subscription,
}

impl AboutView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |_view, window, cx| {
            if window.is_window_active() {
                apply_system_theme(window, cx);
            }
        });
        Self {
            _activation: activation,
        }
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let background_light = !theme.is_dark();
        let icon = crate::ui::icon_path(false, "Auto", background_light);
        let icon_color = crate::ui::icon_color("Auto", background_light);
        let has_size = window.bounds().size.width > px(0.) && window.bounds().size.height > px(0.);

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .p(px(18.))
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(if has_size {
                svg()
                    .path(icon)
                    .size(px(64.))
                    .text_color(icon_color)
                    .into_any_element()
            } else {
                div().w(px(64.)).h(px(64.)).into_any_element()
            })
            .child(
                div()
                    .mt(px(6.))
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child("MicMuteRs"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
            )
            .child(
                div()
                    .mt(px(8.))
                    .max_w(px(280.))
                    .text_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(
                        "A lightweight, non-intrusive microphone mute toggle utility \
                         with native hooks, overlay, and OSD notifications.",
                    ),
            )
            .child(
                Button::new("about-repo")
                    .text()
                    .label("View on GitHub")
                    .on_click(|_event: &ClickEvent, _window, _cx| {
                        if let Err(error) = open::that(REPO_URL) {
                            tracing::error!(%error, "Failed to open repository URL");
                        }
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Author: madbeat14"),
            )
    }
}

/// Handle of the singleton About window.
struct AboutWindow {
    handle: AnyWindowHandle,
}

impl Global for AboutWindow {}

/// Show the About window, creating it on first use.
pub fn show_about(cx: &mut App) {
    if !cx.has_global::<AboutWindow>() {
        open_about_window(cx);
        return;
    }
    let handle = cx.global::<AboutWindow>().handle;
    show_about_window(cx, handle);
}

fn open_about_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(360.), px(280.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("About MicMuteRs".into()),
            appears_transparent: false,
            ..Default::default()
        }),
        show: false,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };

    let opened = open_window(options, cx, |window, cx| {
        window.on_window_should_close(cx, |window, _cx| {
            tracing::info!("About window close requested: hiding");
            win32::hide_window(window);
            false
        });
        cx.new(|cx| AboutView::new(window, cx))
    });

    match opened {
        Ok((handle, _view)) => {
            cx.set_global(AboutWindow { handle });
            // Keep it out of the taskbar; applied on the FIFO worker before the
            // window is shown so the style change cannot race GPUI's update.
            exclude_from_taskbar(cx, handle);
            show_about_window(cx, handle);
            tracing::info!("About window created");
        }
        Err(error) => tracing::error!(?error, "Failed to create About window"),
    }
}

fn show_about_window(cx: &mut App, handle: AnyWindowHandle) {
    let result = handle.update(cx, |_root, window, cx| {
        win32::show_window(window);
        apply_system_theme(window, cx);
    });
    match result {
        Ok(()) => {
            tracing::info!("Showing About window");
            cx.activate(true);
        }
        Err(error) => tracing::error!(?error, "Failed to show About window"),
    }
}

fn exclude_from_taskbar(cx: &mut App, handle: AnyWindowHandle) {
    match handle.update(cx, |_root, window, _cx| win32::hwnd_of(window)) {
        Ok(Some(hwnd)) => win32::exclude_from_taskbar(hwnd),
        Ok(None) => tracing::warn!("About window has no native handle"),
        Err(error) => tracing::warn!(?error, "About window unavailable"),
    }
}
