pub mod client;
pub mod connect;
pub mod host;

use windows_reactor::*;

use crate::{
    app::{Application, Message},
    shell,
};

/// The bottom bar shared by the client and host pages. Shift+Terminate asks to force-kill.
pub fn control_bar(copy_text: &str, context: &ViewContext<Application>) -> View {
    Border::new()
        .padding(16.0)
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .content(
            Grid::new()
                .column_spacing(8.0)
                .columns([GridLength::STAR, GridLength::Auto])
                .children((
                    Button::new()
                        .resource_overrides(critical_button())
                        .on_click(context.message(Message::Terminate))
                        .content(shell::icon_text(shell::GLYPH_CANCEL, "Terminate"))
                        .tooltip("Shift+click to force terminate"),
                    Border::new().grid_column(1).content(shell::copy_button(
                        copy_text,
                        context.message(Message::Copy(copy_text.to_owned())),
                    )),
                )),
        )
}

pub fn card(content: impl Into<View>) -> View {
    Border::new()
        .padding(12.0)
        .corner_radius(8.0)
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .content(content)
}

/// Fluent's critical fill (#C42B1C) with white text, darkened for hover and press.
fn critical_button() -> ResourceOverrides {
    let white = Color::rgb(255, 255, 255);
    [
        ("", Color::rgb(196, 43, 28)),
        ("PointerOver", Color::rgb(176, 39, 25)),
        ("Pressed", Color::rgb(157, 35, 22)),
    ]
    .into_iter()
    .fold(ResourceOverrides::new(), |overrides, (state, fill)| {
        overrides
            .set(format!("ButtonBackground{state}"), fill)
            .set(format!("ButtonBorderBrush{state}"), fill)
            .set(format!("ButtonForeground{state}"), white)
    })
}
