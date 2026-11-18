use mtunnel_core::tunnel::{Session, Snapshot};
use windows_reactor::*;

use crate::{
    app::{Application, Message},
    pages::{self, client::metrics},
    shell,
};

pub fn view(snapshot: &Snapshot, context: &ViewContext<Application>) -> View {
    let token = snapshot.token.as_str();

    // The token is a bearer credential, so it leaves the screen once a client has joined; the
    // copy button in the control bar keeps it reachable.
    let header = if snapshot.sessions.is_empty() {
        let token_view = if token.is_empty() {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    ProgressRing::new().is_active(true).width(20.0).height(20.0),
                    TextBlock::new().text("Generating token…"),
                ))
        } else {
            pages::card(
                Grid::new()
                    .column_spacing(12.0)
                    .columns([GridLength::STAR, GridLength::Auto])
                    .children((
                        TextBlock::new()
                            .text(token)
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap)
                            .is_text_selection_enabled(true),
                        Border::new().grid_column(1).content(shell::copy_button(
                            token,
                            context.message(Message::Copy(token.to_owned())),
                        )),
                    )),
            )
        };
        StackPanel::new().spacing(8.0).children((
            shell::heading("Token"),
            token_view,
            metrics(snapshot),
            shell::secondary("No clients yet"),
        ))
    } else {
        StackPanel::new()
            .spacing(8.0)
            .children((shell::heading("Clients"), metrics(snapshot)))
    };

    let clients = if snapshot.sessions.is_empty() {
        View::empty()
    } else {
        ListView::new()
            .selection_mode(ListViewSelectionMode::None)
            .collection_slot(
                ListViewSlot::Items,
                snapshot.sessions.iter().map(|session| {
                    KeyedView::new(session.id.clone(), client_row(session, context))
                }),
            )
    };

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .children((
            Border::new().padding(16.0).content(header),
            Border::new().grid_row(1).padding(8.0).content(clients),
            Border::new()
                .grid_row(2)
                .content(pages::control_bar(token, context)),
        ))
}

fn client_row(session: &Session, context: &ViewContext<Application>) -> View {
    let tier = session.tier.as_deref().unwrap_or_default();
    let badge = match tier {
        "wireguard" => "WireGuard · direct",
        "quic" => "QUIC · direct",
        "libp2p" => "libp2p relay",
        "" => "Unknown",
        other => other,
    };

    StackPanel::new().spacing(8.0).margin(8.0).children((
        TextBlock::new()
            .text(session.id.as_str())
            .font_size(16.0)
            .text_wrapping(TextWrapping::Wrap)
            .is_text_selection_enabled(true),
        shell::tier_badge(tier, badge),
        shell::secondary(format!(
            "From {}",
            session.addr.as_deref().unwrap_or("unknown")
        ))
        .text_wrapping(TextWrapping::Wrap)
        .is_text_selection_enabled(true),
        Button::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .on_click(context.message(Message::Disconnect(session.id.clone())))
            .content(shell::icon_text(shell::GLYPH_CANCEL, "Disconnect")),
    ))
}
