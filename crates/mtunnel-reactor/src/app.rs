use mtunnel_core::tunnel::{Role, Snapshot, Tunnel};
use windows_reactor::*;

use crate::{
    log_window::LogWindow,
    pages::{self, connect::ConnectInput, connect::ConnectPage},
    shell, system,
};

pub struct Application {
    tunnel: Tunnel,
    snapshot: Snapshot,
    confirm_force_terminate: bool,
    error: Option<String>,
}

#[derive(Clone)]
pub enum Message {
    Changed(u64),
    SetLogViewer(bool),
    Copy(String),
    Terminate,
    ForceTerminateClosed(ContentDialogResult),
    Disconnect(String),
    DismissError,
}

impl Component for Application {
    type Input = Tunnel;
    type Message = Message;

    fn create(tunnel: &Tunnel, context: &ComponentContext<Self>) -> Self {
        let snapshot = tunnel.snapshot();
        shell::watch(context, tunnel, snapshot.revision, Message::Changed);
        Self {
            tunnel: tunnel.clone(),
            snapshot,
            confirm_force_terminate: false,
            error: None,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Changed(revision) => {
                if revision != self.snapshot.revision {
                    self.snapshot = self.tunnel.snapshot();
                }
                shell::watch(
                    context,
                    &self.tunnel,
                    self.snapshot.revision,
                    Message::Changed,
                );
            }
            Message::SetLogViewer(open) => {
                if open == self.snapshot.log_viewer_open {
                    return;
                }
                if !open {
                    self.tunnel.set_log_viewer_open(false);
                } else if context.open_window::<LogWindow>(self.tunnel.clone()) {
                    self.tunnel.set_log_viewer_open(true);
                }
            }
            Message::Copy(text) => {
                if let Err(error) = system::copy_text(&text) {
                    self.error = Some(format!("Could not copy to the clipboard: {error}"));
                }
            }
            Message::Terminate => {
                if system::is_shift_down() {
                    self.confirm_force_terminate = true;
                } else {
                    self.tunnel.shutdown();
                }
            }
            Message::ForceTerminateClosed(result) => {
                self.confirm_force_terminate = false;
                if result == ContentDialogResult::Primary {
                    self.tunnel.kill();
                }
            }
            Message::Disconnect(session_id) => self.tunnel.disconnect(&session_id),
            Message::DismissError => self.error = None,
        }
    }

    fn view(&self, tunnel: &Tunnel, context: &mut ViewContext<Self>) -> View {
        context.window_title("MTunnel");
        context.window_visuals(shell::fixed_visuals(400.0, 600.0));

        // Closing the main window ends the app, so the backend and the log window go with it.
        let owned = tunnel.clone();
        context.use_effect("tunnel-lifetime", (), move || {
            Some(Box::new(move || {
                owned.kill();
                owned.set_log_viewer_open(false);
            }))
        });

        context.use_effect("fixed-size", (), || {
            system::lock_window_size("MTunnel");
            None
        });

        let page = match (self.snapshot.running, self.snapshot.role) {
            (true, Some(Role::Client)) => pages::client::view(&self.snapshot, context),
            (true, Some(Role::Host)) => pages::host::view(&self.snapshot, context),
            _ => View::component::<ConnectPage>(ConnectInput {
                tunnel: tunnel.clone(),
                log_viewer_open: self.snapshot.log_viewer_open,
                on_log_viewer: context.callback(Message::SetLogViewer),
            }),
        };

        let error = InfoBar::new()
            .severity(InfoBarSeverity::Error)
            .title("Error")
            .message(self.error.clone().unwrap_or_default())
            .is_open(self.error.is_some())
            .on_closed(context.message(Message::DismissError));

        let force_terminate = ContentDialog::new()
            .title("Force terminate tunnel")
            .primary_button_text("Terminate")
            .close_button_text("Cancel")
            .is_open(self.confirm_force_terminate)
            .on_closed(context.callback(Message::ForceTerminateClosed))
            .content("Connected peers may lose data.");

        shell::frame(
            "MTunnel",
            Icon::image_data(EncodedImage::from_static(include_bytes!(
                "../../../packaging/Assets/StoreLogo.scale-200.png"
            ))),
            Grid::new()
                .rows([GridLength::Auto, GridLength::STAR])
                .children((
                    error,
                    Grid::new()
                        .grid_row(1)
                        .children((page,))
                        .content_dialog(force_terminate),
                )),
        )
    }
}
