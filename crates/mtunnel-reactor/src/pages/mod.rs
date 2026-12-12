pub mod client;
pub mod connect;
pub mod host;

use windows_reactor::*;

use crate::{
    app::{Application, Message},
    shell,
};

/// The bottom bar shared by the client and host pages. Shift+Terminate asks to force-kill.
/// `copy_text` is `None` while the page shows the value in a [`copy_card`], which has its own
/// copy button.
pub fn control_bar(copy_text: Option<&str>, context: &ViewContext<Application>) -> View {
    let mut children: Vec<View> = vec![
        Button::new()
            .resource_overrides(critical_button())
            .on_click(context.message(Message::Terminate))
            .content(shell::icon_text(shell::GLYPH_CANCEL, "Terminate"))
            .tooltip("Shift+click to force terminate"),
    ];
    if let Some(copy_text) = copy_text {
        children.push(
            Border::new()
                .grid_column(1)
                .content(shell::copy_button(
                    copy_text,
                    context.message(Message::Copy(copy_text.to_owned())),
                ))
                .into(),
        );
    }

    Border::new()
        .padding(16.0)
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .content(
            Grid::new()
                .column_spacing(8.0)
                .columns([GridLength::STAR, GridLength::Auto])
                .children(children),
        )
        .into()
}

pub fn card(content: impl Into<View>) -> View {
    Border::new()
        .padding(12.0)
        .corner_radius(8.0)
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .content(content)
        .into()
}

/// A card showing `value` above a full-width button that copies `text`.
pub fn copy_card(value: impl Into<View>, text: &str, context: &ViewContext<Application>) -> View {
    card(
        StackPanel::new().spacing(12.0).children((
            value,
            Button::new()
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .on_click(context.message(Message::Copy(text.to_owned())))
                .content(shell::icon_text(shell::GLYPH_COPY, "Copy")),
        )),
    )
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
