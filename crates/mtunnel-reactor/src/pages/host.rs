use mtunnel_core::tunnel::{Session, Snapshot};
use windows_reactor::*;

use crate::{
    app::{Application, Message},
    pages, shell,
};

pub fn view(snapshot: &Snapshot, context: &ViewContext<Application>) -> View {
    let token = snapshot.token.as_str();
    let token_card_shown = snapshot.sessions.is_empty() && !token.is_empty();

    // The token is a bearer credential, so it leaves the screen once a client has joined; the
    // control bar's copy button then keeps it reachable.
    let header: View = if snapshot.sessions.is_empty() {
        let token_view = if token.is_empty() {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    ProgressRing::new().is_active(true).width(20.0).height(20.0),
                    TextBlock::new().text("Generating token…"),
                ))
                .into()
        } else {
            // A read-only TextBox, unlike TextBlock, wraps base64 at any character rather than
            // only at `/` and `+`, and its selection copies the token unaltered.
            pages::copy_card(
                TextBox::new()
                    .text(token)
                    .is_read_only(true)
                    .text_wrapping(TextWrapping::Wrap),
                token,
                context,
            )
        };
        StackPanel::new()
            .spacing(8.0)
            .children((
                shell::heading("Token"),
                token_view,
                shell::secondary("No clients yet"),
            ))
            .into()
    } else {
        shell::heading("Clients").into()
    };

    let mut clients = Border::new().grid_row(1).padding(8.0);
    if !snapshot.sessions.is_empty() {
        clients = clients.content(
            ListView::new()
                .selection_mode(ListViewSelectionMode::None)
                .items(snapshot.sessions.iter().map(|session| {
                    DataItem::new(session.id.clone(), session.id.as_str())
                        .content(client_row(session, context))
                })),
        );
    }

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .children((
            Border::new().padding(16.0).content(header),
            clients,
            Border::new().grid_row(2).content(pages::control_bar(
                (!token_card_shown).then_some(token),
                context,
            )),
        ))
        .into()
}

fn client_row(session: &Session, context: &ViewContext<Application>) -> View {
    let tier = session.tier.as_deref().unwrap_or_default();
    let badge = match tier {
        "punch" => "Direct path",
        "libp2p" => "libp2p relay",
        "" => "Unknown",
        other => other,
    };

    StackPanel::new()
        .spacing(8.0)
        .margin(8.0)
        .children((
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
        .into()
}
