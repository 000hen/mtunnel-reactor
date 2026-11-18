use mtunnel_core::{status::Phase, tunnel::Snapshot};
use windows_reactor::*;

use crate::{
    app::{Application, Message},
    pages, shell,
};

pub fn view(snapshot: &Snapshot, context: &ViewContext<Application>) -> View {
    let status = &snapshot.status;
    let session = snapshot
        .sessions
        .first()
        .filter(|session| session.port.is_some_and(|port| port != 0));
    let address = session
        .and_then(|session| session.port)
        .map(|port| format!("localhost:{port}"))
        .unwrap_or_default();

    let body = match session {
        None => StackPanel::new().spacing(12.0).children((
            shell::heading("Establishing connection"),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    ProgressRing::new().is_active(true).width(20.0).height(20.0),
                    TextBlock::new().text(match status.phase {
                        Phase::Idle => "Connecting to peer…",
                        phase => phase.text(),
                    }),
                )),
        )),
        Some(session) => StackPanel::new().spacing(12.0).children((
            StackPanel::new().spacing(4.0).children((
                shell::heading("Connected"),
                shell::tier_badge(&status.tier, status.tier_text()),
                shell::secondary(format!("Session {}", session.id))
                    .is_text_selection_enabled(true)
                    .text_wrapping(TextWrapping::Wrap),
            )),
            InfoBar::new()
                .severity(InfoBarSeverity::Warning)
                .title("Running over the libp2p relay")
                .message(status.fallback_reason().unwrap_or_default())
                .is_closable(false)
                .is_open(status.is_on_floor()),
            pages::card(
                Grid::new()
                    .column_spacing(12.0)
                    .columns([GridLength::STAR, GridLength::Auto])
                    .children((
                        TextBlock::new()
                            .text(address.as_str())
                            .font_size(32.0)
                            .text_wrapping(TextWrapping::Wrap)
                            .is_text_selection_enabled(true),
                        Border::new().grid_column(1).content(shell::copy_button(
                            &address,
                            context.message(Message::Copy(address.clone())),
                        )),
                    )),
            ),
            shell::secondary("Reachable from this machine only."),
            metrics(snapshot),
        )),
    };

    Grid::new()
        .rows([GridLength::STAR, GridLength::Auto])
        .children((
            Border::new().padding(16.0).content(body),
            Border::new()
                .grid_row(1)
                .content(pages::control_bar(&address, context)),
        ))
}

pub fn metrics(snapshot: &Snapshot) -> View {
    let status = &snapshot.status;
    if !status.has_live_metrics {
        return View::empty();
    }
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(16.0)
        .children((
            TextBlock::new().text(status.throughput_text()),
            shell::secondary(status.totals_text()),
        ))
}
