use std::{collections::VecDeque, rc::Rc};

use mtunnel_core::{
    diagnostics::Level,
    tunnel::{Channel, LogLine, MAX_LOG_LINES, Tunnel},
};
use windows_reactor::*;

use crate::shell;

const LEVELS: [(&str, Level); 3] = [
    ("All detail", Level::Debug),
    ("Info and above", Level::Info),
    ("Warnings only", Level::Warn),
];

const CHANNELS: [Channel; 4] = [
    Channel::App,
    Channel::StdOut,
    Channel::StdIn,
    Channel::StdErr,
];

pub struct LogWindow {
    tunnel: Tunnel,
    lines: VecDeque<LogLine>,
    last_sequence: Option<u64>,
    /// Bumped whenever the visible key set can change, as `VirtualSource` requires.
    key_revision: u64,
    level: usize,
    hidden_channels: Vec<Channel>,
    show_raw: bool,
}

#[derive(Clone)]
pub enum Message {
    Changed(u64),
    Clear,
    Level(Option<usize>),
    Channel(Channel, bool),
    ShowRaw(bool),
}

impl Component for LogWindow {
    type Input = Tunnel;
    type Message = Message;

    fn create(tunnel: &Tunnel, context: &ComponentContext<Self>) -> Self {
        let mut window = Self {
            tunnel: tunnel.clone(),
            lines: VecDeque::new(),
            last_sequence: None,
            key_revision: 0,
            level: 0,
            hidden_channels: Vec::new(),
            show_raw: false,
        };
        window.pull();
        shell::watch(
            context,
            tunnel,
            tunnel.snapshot().revision,
            Message::Changed,
        );
        window
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Changed(revision) => {
                if !self.tunnel.snapshot().log_viewer_open {
                    let _ = context.close_window();
                    return;
                }
                self.pull();
                shell::watch(context, &self.tunnel, revision, Message::Changed);
            }
            Message::Clear => self.lines.clear(),
            Message::Level(index) => self.level = index.unwrap_or(0).min(LEVELS.len() - 1),
            Message::Channel(channel, visible) => {
                self.hidden_channels.retain(|hidden| *hidden != channel);
                if !visible {
                    self.hidden_channels.push(channel);
                }
            }
            Message::ShowRaw(show) => self.show_raw = show,
        }
        self.key_revision += 1;
    }

    fn view(&self, tunnel: &Tunnel, context: &mut ViewContext<Self>) -> View {
        context.window_title("MTunnel Log");
        context.window_visuals(
            WindowVisuals::new()
                .backdrop(SystemBackdrop::Mica)
                .client_size(720.0, 520.0),
        );

        // Closing this window by hand must clear the main window's log viewer checkbox.
        let owned = tunnel.clone();
        context.use_effect("viewer-open", (), move || {
            Some(Box::new(move || owned.set_log_viewer_open(false)))
        });

        let minimum = LEVELS[self.level].1;
        // Newest first: Reactor has no scroll-into-view, so the latest line stays in sight.
        let visible: Rc<Vec<LogLine>> = Rc::new(
            self.lines
                .iter()
                .rev()
                .filter(|line| {
                    line.level >= minimum && !self.hidden_channels.contains(&line.channel)
                })
                .cloned()
                .collect(),
        );
        let show_raw = self.show_raw;
        let keys = Rc::clone(&visible);
        let source = VirtualSource::new(
            self.key_revision,
            visible.len(),
            move |index| keys[index].sequence,
            move |index| entry(&visible[index], show_raw),
        );

        let mut toolbar: Vec<View> = vec![
            Button::new()
                .on_click(context.message(Message::Clear))
                .content(shell::icon_text(shell::GLYPH_DELETE, "Clear"))
                .into(),
            ComboBox::new()
                .min_width(140.0)
                .items_source(LEVELS.iter().map(|(name, _)| *name))
                .selected_index(self.level)
                .on_selection_changed(context.callback(Message::Level))
                .into(),
        ];
        toolbar.extend(CHANNELS.map(|channel| {
            CheckBox::new()
                .is_checked(!self.hidden_channels.contains(&channel))
                .on_is_checked_changed(context.callback(move |visible: Option<bool>| {
                    Message::Channel(channel, visible == Some(true))
                }))
                .content(channel.name())
                .into()
        }));
        toolbar.push(
            CheckBox::new()
                .is_checked(self.show_raw)
                .on_is_checked_changed(
                    context.callback(|show: Option<bool>| Message::ShowRaw(show == Some(true))),
                )
                .content("Show raw")
                .into(),
        );

        shell::frame(
            "MTunnel Log",
            Icon::font(shell::GLYPH_LOG),
            Grid::new()
                .rows([GridLength::Auto, GridLength::STAR])
                .row_spacing(8.0)
                .margin(12.0)
                .children((
                    ScrollViewer::new()
                        .horizontal_scroll_bar_visibility(ScrollBarVisibility::Auto)
                        .vertical_scroll_bar_visibility(ScrollBarVisibility::Disabled)
                        .content(
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .spacing(8.0)
                                .keyed_children(
                                    toolbar
                                        .into_iter()
                                        .enumerate()
                                        .map(|(index, view)| keyed(index, view)),
                                ),
                        ),
                    ScrollViewer::new()
                        .grid_row(1)
                        .content(ItemsRepeater::new().virtual_source(source)),
                )),
        )
    }
}

impl LogWindow {
    fn pull(&mut self) {
        let fresh = self.tunnel.log_after(self.last_sequence);
        if let Some(last) = fresh.last() {
            self.last_sequence = Some(last.sequence);
        }
        self.lines.extend(fresh);
        while self.lines.len() > MAX_LOG_LINES {
            self.lines.pop_front();
        }
    }
}

fn entry(line: &LogLine, show_raw: bool) -> View {
    let header = TextBlock::new()
        .text(format!(
            "{}  |  {}  |  {}",
            line.level.name(),
            line.channel.name(),
            line.time
        ))
        .font_size(12.0)
        .font_weight(FontWeight::BOLD);
    let header = match line.level {
        Level::Error => header.foreground(shell::ERROR_COLOR),
        Level::Warn => header.foreground(shell::WARN_COLOR),
        Level::Debug | Level::Info => header.opacity(shell::SECONDARY_OPACITY),
    };

    let mut children: Vec<View> = vec![
        header.into(),
        TextBlock::new()
            .text(if show_raw {
                line.raw.as_str()
            } else {
                line.text.as_str()
            })
            .text_wrapping(TextWrapping::Wrap)
            .is_text_selection_enabled(true)
            .into(),
    ];
    if let (Some(detail), false) = (&line.detail, show_raw) {
        children.push(
            shell::secondary(detail)
                .font_size(11.0)
                .text_wrapping(TextWrapping::Wrap)
                .is_text_selection_enabled(true)
                .into(),
        );
    }

    Border::new()
        .padding(8.0)
        .content(StackPanel::new().spacing(4.0).children(children))
        .into()
}
