use std::time::Duration;

use mtunnel_core::tunnel::Tunnel;
use windows_reactor::*;

pub const GLYPH_ADD: &str = "\u{E72D}";
pub const GLYPH_CANCEL: &str = "\u{E711}";
pub const MONOSPACE: &str = "Cascadia Mono, Consolas";
pub const GLYPH_LOG: &str = "\u{E9A4}";
pub const GLYPH_COPY: &str = "\u{E8C8}";
pub const GLYPH_DELETE: &str = "\u{E74D}";
pub const GLYPH_LINK: &str = "\u{E71B}";
pub const GLYPH_SETTINGS: &str = "\u{E713}";

pub const SECONDARY_OPACITY: f64 = 0.7;

const DIRECT_COLOR: Color = Color::rgb(60, 179, 113);
const RELAY_COLOR: Color = Color::rgb(218, 165, 32);
const UNKNOWN_COLOR: Color = Color::rgb(128, 128, 128);
pub const WARN_COLOR: Color = Color::rgb(218, 165, 32);
pub const ERROR_COLOR: Color = Color::rgb(205, 92, 92);

pub fn fixed_visuals(width: f64, height: f64) -> WindowVisuals {
    WindowVisuals::new()
        .backdrop(SystemBackdrop::Mica)
        .maximizable(false)
        .client_size(width, height)
        .constraints(WindowConstraints {
            min_width: Some(width),
            min_height: Some(height),
            max_width: Some(width),
            max_height: Some(height),
        })
}

pub fn frame(title: &str, icon: Icon, content: impl Into<View>) -> View {
    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            TitleBar::new()
                .title(title)
                .icon(icon)
                .preferred_height(WindowTitleBarHeight::Standard),
            Border::new().grid_row(1).content(content),
        ))
        .into()
}

pub fn icon_text(glyph: &str, text: &str) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((FontIcon::new().glyph(glyph), TextBlock::new().text(text)))
        .into()
}

pub fn heading(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(20.0)
        .font_weight(windows_reactor::FontWeight::SEMI_BOLD)
}

pub fn secondary(text: impl AsRef<str>) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(12.0)
        .opacity(SECONDARY_OPACITY)
}

/// Green for the punched path, amber for the relay floor.
pub fn tier_color(tier: &str) -> Color {
    match tier {
        "punch" => DIRECT_COLOR,
        "libp2p" => RELAY_COLOR,
        _ => UNKNOWN_COLOR,
    }
}

pub fn tier_badge(tier: &str, text: impl AsRef<str>) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            windows_reactor::Ellipse::new()
                .width(10.0)
                .height(10.0)
                .vertical_alignment(windows_reactor::VerticalAlignment::Center)
                .fill(tier_color(tier)),
            TextBlock::new().text(text),
        ))
        .into()
}

/// Waits off the UI thread for the next tunnel revision and delivers it as a message.
///
/// Bursts are coalesced so a busy backend does not re-render once per log line.
pub fn watch<C: Component>(
    context: &ComponentContext<C>,
    tunnel: &Tunnel,
    revision: u64,
    message: fn(u64) -> C::Message,
) where
    C::Message: Send,
{
    let tunnel = tunnel.clone();
    let _ = context.spawn_background(move |cancel| {
        loop {
            if let Some(next) = tunnel.wait_for_change(revision, Duration::from_millis(250)) {
                std::thread::sleep(Duration::from_millis(40));
                return message(next);
            }
            if cancel.is_cancelled() {
                return message(revision);
            }
        }
    });
}

pub fn copy_button(text: &str, on_click: impl windows_reactor::IntoUnitCallback) -> View {
    windows_reactor::Button::new()
        .is_enabled(!text.is_empty())
        .vertical_alignment(windows_reactor::VerticalAlignment::Top)
        .on_click(on_click)
        .content(FontIcon::new().glyph(GLYPH_COPY))
        .tooltip("Copy")
}
