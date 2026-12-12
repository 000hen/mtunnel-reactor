use std::rc::Rc;

use mtunnel_core::{
    config::{
        self, CONNECTION_MODES, Choice, DHT_MODES, MAX_DIRECT_TIMEOUT_SECONDS,
        MAX_HANDSHAKE_TIMEOUT_SECONDS, MAX_PUNCH_ATTEMPTS, Preset, Settings, TRANSPORTS,
        TUNNEL_MODES,
    },
    tunnel::{StartError, Tunnel},
};
use windows_reactor::*;

use crate::shell;

#[derive(Clone, PartialEq)]
pub struct ConnectInput {
    pub tunnel: Tunnel,
    pub log_viewer_open: bool,
    pub on_log_viewer: Callback<bool>,
}

pub struct ConnectPage {
    input: ConnectInput,
    token: String,
    port: String,
    host_open: bool,
    host_port: String,
    host_network: usize,
    settings_open: bool,
    nat_expanded: bool,
    signalling_expanded: bool,
    settings: Settings,
    error: Option<String>,
}

#[derive(Clone)]
pub enum Message {
    Token(String),
    Port(String),
    Connect,
    OpenHost,
    HostPort(String),
    HostNetwork(Option<usize>),
    HostClosed(ContentDialogResult),
    OpenSettings,
    CloseSettings,
    NatExpanded(bool),
    SignallingExpanded(bool),
    Edit(Edit),
    LogViewer(bool),
    DismissError,
}

#[derive(Clone)]
pub enum Edit {
    Preset(Option<usize>),
    TunnelMode(Option<usize>),
    ConnectionMode(Option<usize>),
    Transport(Option<usize>),
    DhtMode(Option<usize>),
    PunchAttempts(Option<f64>),
    PunchTimeout(Option<f64>),
    PunchGatherTimeout(Option<f64>),
    HandshakeTimeout(Option<f64>),
    DirectTimeout(Option<f64>),
    Relays(String),
    Diagnostic(bool),
}

impl Component for ConnectPage {
    type Input = ConnectInput;
    type Message = Message;

    fn create(input: &ConnectInput, _context: &ComponentContext<Self>) -> Self {
        Self {
            input: input.clone(),
            token: String::new(),
            port: String::new(),
            host_open: false,
            host_port: String::new(),
            host_network: 0,
            settings_open: false,
            nat_expanded: false,
            signalling_expanded: false,
            settings: Settings::load(),
            error: None,
        }
    }

    fn input_changed(&mut self, input: &ConnectInput, _context: &ComponentContext<Self>) {
        self.input = input.clone();
    }

    fn update(&mut self, message: Message, _context: &ComponentContext<Self>) {
        match message {
            Message::Token(token) => self.token = token,
            Message::Port(port) => accept_port(&mut self.port, port),
            Message::Connect => {
                let port = self.port.parse().unwrap_or(0);
                let result = self.input.tunnel.start_client(
                    self.token.trim(),
                    port,
                    &self.settings.configuration(),
                );
                self.report(result);
            }
            Message::OpenHost => self.host_open = true,
            Message::HostPort(port) => accept_port(&mut self.host_port, port),
            Message::HostNetwork(index) => self.host_network = index.unwrap_or(0),
            Message::HostClosed(result) => {
                self.host_open = false;
                if result != ContentDialogResult::Primary {
                    return;
                }
                let port = self.host_port.parse().unwrap_or(0);
                let result = self.input.tunnel.start_host(
                    port,
                    config::NETWORKS[self.host_network],
                    &self.settings.configuration(),
                );
                self.report(result);
            }
            Message::OpenSettings => self.settings_open = true,
            Message::CloseSettings => self.settings_open = false,
            Message::NatExpanded(expanded) => self.nat_expanded = expanded,
            Message::SignallingExpanded(expanded) => self.signalling_expanded = expanded,
            Message::Edit(edit) => {
                apply_edit(&mut self.settings, edit);
                if let Err(error) = self.settings.save() {
                    self.error = Some(format!("Could not save connection settings: {error}"));
                }
            }
            Message::LogViewer(open) => {
                self.input.on_log_viewer.call(open);
            }
            Message::DismissError => self.error = None,
        }
    }

    fn view(&self, input: &ConnectInput, context: &mut ViewContext<Self>) -> View {
        let form = StackPanel::new().spacing(12.0).children((
            TextBlock::new()
                .text("Enter a token to connect")
                .font_size(18.0)
                .font_weight(FontWeight::SEMI_BOLD),
            TextBlock::new()
                .text("If you just received a token, enter it here to connect to the server.")
                .text_wrapping(TextWrapping::Wrap),
            Grid::new()
                .column_spacing(12.0)
                .columns([GridLength::STAR, GridLength::Pixel(80.0)])
                .children((
                    TextBox::new()
                        .text(self.token.as_str())
                        .placeholder_text("Enter token here")
                        .on_text_changed(
                            context.callback(|text: Rc<str>| Message::Token(text.to_string())),
                        ),
                    TextBox::new()
                        .grid_column(1)
                        .text(self.port.as_str())
                        .placeholder_text("Port")
                        .on_text_changed(
                            context.callback(|text: Rc<str>| Message::Port(text.to_string())),
                        ),
                )),
            Button::new()
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .is_enabled(!self.token.trim().is_empty())
                .on_click(context.message(Message::Connect))
                .content(shell::icon_text(shell::GLYPH_LINK, "Connect")),
            Border::new()
                .height(1.0)
                .margin(4.0)
                .background(ThemeBrush::PrimaryText)
                .opacity(0.2),
            Button::new()
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .on_click(context.message(Message::OpenHost))
                .content(shell::icon_text(shell::GLYPH_ADD, "Create a new Tunnel")),
            Grid::new()
                .column_spacing(8.0)
                .columns([GridLength::STAR, GridLength::Auto])
                .children((
                    CheckBox::new()
                        .is_checked(input.log_viewer_open)
                        .on_is_checked_changed(context.callback(|checked: Option<bool>| {
                            Message::LogViewer(checked == Some(true))
                        }))
                        .content("Enable logviewer"),
                    Border::new().grid_column(1).content(
                        Button::new()
                            .on_click(context.message(Message::OpenSettings))
                            .content(FontIcon::new().glyph(shell::GLYPH_SETTINGS))
                            .tooltip("Connection settings"),
                    ),
                )),
            InfoBar::new()
                .severity(InfoBarSeverity::Error)
                .title("Could not start")
                .message(self.error.clone().unwrap_or_default())
                .is_open(self.error.is_some())
                .on_closed(context.message(Message::DismissError)),
        ));

        Border::new()
            .padding(24.0)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Center)
            .content(form.content_dialog(self.host_dialog(context)))
            .content_dialog(self.settings_dialog(context))
    }
}

impl ConnectPage {
    fn report(&mut self, result: Result<(), StartError>) {
        self.error = result.err().map(|error| error.to_string());
    }

    fn host_dialog(&self, context: &ViewContext<Self>) -> ContentDialog {
        let port_valid = self.host_port.parse::<u16>().is_ok_and(|port| port != 0);

        ContentDialog::new()
            .title("Create new host")
            .primary_button_text("Create")
            .close_button_text("Cancel")
            .is_primary_button_enabled(port_valid)
            .is_open(self.host_open)
            .on_closed(context.callback(Message::HostClosed))
            .content(
                StackPanel::new().spacing(8.0).children((
                    TextBox::new()
                        .text(self.host_port.as_str())
                        .placeholder_text("1–65535")
                        .on_text_changed(
                            context.callback(|text: Rc<str>| Message::HostPort(text.to_string())),
                        )
                        .header("Port"),
                    ComboBox::new()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .items_source(config::NETWORKS.iter().copied())
                        .selected_index(self.host_network)
                        .on_selection_changed(context.callback(Message::HostNetwork))
                        .header("Protocol"),
                )),
            )
    }

    fn settings_dialog(&self, context: &ViewContext<Self>) -> ContentDialog {
        let preset = self.settings.preset;
        let preset_index = Preset::ALL.iter().position(|p| *p == preset).unwrap_or(0);

        let mut children: Vec<View> = vec![
            ComboBox::new()
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .items_source(Preset::ALL.iter().map(|preset| preset.name()))
                .selected_index(preset_index)
                .on_selection_changed(edit(context, Edit::Preset))
                .header("Preset")
                .into(),
            shell::secondary(preset.summary()).into(),
        ];
        if preset == Preset::Custom {
            children.push(self.custom_settings(context));
        }

        ContentDialog::new()
            .title("Connection settings")
            .close_button_text("Done")
            .is_open(self.settings_open)
            .on_closed(context.callback(|_| Message::CloseSettings))
            .content(
                ScrollViewer::new()
                    .max_height(420.0)
                    .content(StackPanel::new().spacing(8.0).children(children)),
            )
    }
}

impl ConnectPage {
    fn custom_settings(&self, context: &ViewContext<Self>) -> View {
        let configuration = &self.settings.custom;
        let seconds = |header: &str, value: u32, maximum: f64, map: fn(Option<f64>) -> Edit| {
            number_box(header, value, maximum, edit(context, map))
        };

        StackPanel::new()
            .spacing(8.0)
            .children((
                choice_box(
                    "Tunnel type",
                    TUNNEL_MODES,
                    &configuration.tunnel_mode,
                    edit(context, Edit::TunnelMode),
                ),
                Expander::new()
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .is_expanded(self.nat_expanded)
                    .on_is_expanded_changed(context.callback(Message::NatExpanded))
                    .header("NAT traversal")
                    .content(StackPanel::new().spacing(8.0).children((
                        seconds(
                            "Hole punch attempts",
                            configuration.punch_attempts,
                            10.0,
                            Edit::PunchAttempts,
                        ),
                        seconds(
                            "Seconds per hole punch attempt",
                            configuration.punch_timeout_seconds,
                            120.0,
                            Edit::PunchTimeout,
                        ),
                        seconds(
                            "Seconds to collect addresses",
                            configuration.punch_gather_timeout_seconds,
                            60.0,
                            Edit::PunchGatherTimeout,
                        ),
                        seconds(
                            "Seconds to bring the tunnel up",
                            configuration.handshake_timeout_seconds,
                            f64::from(MAX_HANDSHAKE_TIMEOUT_SECONDS),
                            Edit::HandshakeTimeout,
                        ),
                    ))),
                Expander::new()
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .is_expanded(self.signalling_expanded)
                    .on_is_expanded_changed(context.callback(Message::SignallingExpanded))
                    .header("libp2p signalling")
                    .content(
                        StackPanel::new().spacing(8.0).children((
                            choice_box(
                                "Connection policy",
                                CONNECTION_MODES,
                                &configuration.connection_mode,
                                edit(context, Edit::ConnectionMode),
                            ),
                            choice_box(
                                "Transport (must match on both peers)",
                                TRANSPORTS,
                                &configuration.transport,
                                edit(context, Edit::Transport),
                            ),
                            choice_box(
                                "Client DHT lifecycle",
                                DHT_MODES,
                                &configuration.dht_mode,
                                edit(context, Edit::DhtMode),
                            ),
                            seconds(
                                "Seconds before relay fallback",
                                configuration.direct_timeout_seconds,
                                f64::from(MAX_DIRECT_TIMEOUT_SECONDS),
                                Edit::DirectTimeout,
                            ),
                            TextBox::new()
                                .text(configuration.relay_addresses.as_str())
                                .placeholder_text("/…/p2p/<peer-id>, …")
                                .on_text_changed(edit(context, |text: Rc<str>| {
                                    Edit::Relays(text.to_string())
                                }))
                                .header("Dedicated relays (host only)"),
                        )),
                    ),
                CheckBox::new()
                    .is_checked(configuration.diagnostic)
                    .on_is_checked_changed(edit(context, |checked: Option<bool>| {
                        Edit::Diagnostic(checked == Some(true))
                    }))
                    .content("Diagnostic logging and live statistics"),
            ))
            .into()
    }
}

fn edit<T: 'static>(context: &ViewContext<ConnectPage>, map: fn(T) -> Edit) -> Callback<T> {
    context.callback(move |value| Message::Edit(map(value)))
}

fn choice_box(
    header: &str,
    choices: &'static [Choice],
    selected: &str,
    on_changed: Callback<Option<usize>>,
) -> View {
    ComboBox::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .items_source(choices.iter().map(|choice| choice.label))
        .selected_index(
            choices
                .iter()
                .position(|choice| choice.tag == selected)
                .unwrap_or(0),
        )
        .on_selection_changed(on_changed)
        .header(header)
        .into()
}

fn number_box(header: &str, value: u32, maximum: f64, on_changed: Callback<Option<f64>>) -> View {
    NumberBox::new()
        .minimum(1.0)
        .maximum(maximum)
        .value(f64::from(value))
        .on_value_changed(on_changed)
        .header(header)
        .into()
}

fn apply_edit(settings: &mut Settings, edit: Edit) {
    let custom = &mut settings.custom;
    let tag = |choices: &[Choice], index: Option<usize>| {
        choices
            .get(index.unwrap_or(0))
            .unwrap_or(&choices[0])
            .tag
            .to_owned()
    };
    // An emptied NumberBox reports no value; fall back to the minimum rather than an invalid 0.
    let whole = |value: Option<f64>, maximum: u32| {
        value
            .filter(|value| value.is_finite())
            .map_or(1, |value| (value as u32).clamp(1, maximum))
    };

    match edit {
        Edit::Preset(index) => {
            settings.preset = Preset::ALL[index.unwrap_or(0).min(Preset::ALL.len() - 1)];
        }
        Edit::TunnelMode(index) => custom.tunnel_mode = tag(TUNNEL_MODES, index),
        Edit::ConnectionMode(index) => custom.connection_mode = tag(CONNECTION_MODES, index),
        Edit::Transport(index) => custom.transport = tag(TRANSPORTS, index),
        Edit::DhtMode(index) => custom.dht_mode = tag(DHT_MODES, index),
        Edit::PunchAttempts(value) => custom.punch_attempts = whole(value, MAX_PUNCH_ATTEMPTS),
        Edit::PunchTimeout(value) => custom.punch_timeout_seconds = whole(value, u32::MAX),
        Edit::PunchGatherTimeout(value) => {
            custom.punch_gather_timeout_seconds = whole(value, u32::MAX)
        }
        Edit::HandshakeTimeout(value) => {
            custom.handshake_timeout_seconds = whole(value, MAX_HANDSHAKE_TIMEOUT_SECONDS)
        }
        Edit::DirectTimeout(value) => {
            custom.direct_timeout_seconds = whole(value, MAX_DIRECT_TIMEOUT_SECONDS)
        }
        Edit::Relays(text) => custom.relay_addresses = text,
        Edit::Diagnostic(enabled) => custom.diagnostic = enabled,
    }
}

/// Keeps only empty text or a port number in 1–65535; anything else leaves the field unchanged.
fn accept_port(field: &mut String, text: String) {
    if text.is_empty() || text.parse::<u16>().is_ok_and(|port| port != 0) {
        *field = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_field_rejects_non_ports() {
        let mut field = "80".to_owned();
        for rejected in ["abc", "0", "65536", "-1", "8 0"] {
            accept_port(&mut field, rejected.to_owned());
            assert_eq!(field, "80");
        }
        accept_port(&mut field, "65535".to_owned());
        assert_eq!(field, "65535");
        accept_port(&mut field, String::new());
        assert_eq!(field, "");
    }

    #[test]
    fn edits_update_custom_configuration() {
        let mut settings = Settings::default();
        apply_edit(&mut settings, Edit::Preset(Some(4)));
        apply_edit(&mut settings, Edit::Transport(Some(2)));
        apply_edit(&mut settings, Edit::PunchAttempts(None));
        apply_edit(&mut settings, Edit::HandshakeTimeout(Some(30.7)));

        assert_eq!(settings.preset, Preset::Custom);
        let configuration = settings.configuration();
        assert_eq!(configuration.transport, "tcp");
        assert_eq!(configuration.punch_attempts, 1);
        assert_eq!(configuration.handshake_timeout_seconds, 30);
    }
}
