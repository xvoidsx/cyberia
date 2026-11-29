use crate::{close, consumed};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Row, Table, Widget};

use crate::theme::role;
use crate::widgets::get_margin;

use super::EventResult;

/// A row in the help popup: either a section header or a key/command
/// with its description.
enum HelpRow {
    Section(&'static str),
    Entry(&'static str, &'static str),
}

#[derive(Default)]
pub struct Help {
    commands: bool,
    /// How many rows are scrolled off the top.
    scroll: usize,
}

impl Help {
    pub fn widget(&self) -> HelpWidget {
        HelpWidget {
            commands: self.commands,
            scroll: self.scroll,
        }
    }

    pub fn key_event(&mut self, event: &KeyEvent) -> EventResult {
        match event.code {
            KeyCode::Char('?') => {
                self.commands = !self.commands;
                self.scroll = 0;
                consumed!()
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.scroll = self.scroll.saturating_add(1);
                consumed!()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.scroll = self.scroll.saturating_sub(1);
                consumed!()
            }
            KeyCode::Char('d') if event.modifiers.contains(KeyModifiers::CONTROL) => {
                self.scroll = self.scroll.saturating_add(10);
                consumed!()
            }
            KeyCode::Char('u') if event.modifiers.contains(KeyModifiers::CONTROL) => {
                self.scroll = self.scroll.saturating_sub(10);
                consumed!()
            }
            _ => close!(),
        }
    }
}

pub struct HelpWidget {
    commands: bool,
    scroll: usize,
}

impl Widget for HelpWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let (title, key_width, rows) = if self.commands {
            ("Help — Commands", 9, command_rows())
        } else {
            ("Help — Keys", 7, key_rows())
        };

        // The popup never grows past the terminal: on a short screen it
        // caps and scrolls instead of pushing rows off the bottom.
        let needed = rows.len() as u16 + 7;
        let height = needed.min(area.height.saturating_sub(2)).max(8);
        // header row + borders + margins + the footer line
        let visible = (height as usize).saturating_sub(7).max(1);
        let max_scroll = rows.len().saturating_sub(visible);
        let scroll = self.scroll.min(max_scroll);
        let shown: Vec<Row<'static>> = rows
            .into_iter()
            .skip(scroll)
            .take(visible)
            .map(|row| match row {
                HelpRow::Section(name) => Row::new(vec!["", name]).style(role::accent_bold()),
                HelpRow::Entry(key, desc) => Row::new(vec![key, desc]),
            })
            .collect();

        let area = Layout::default()
            .direction(Direction::Horizontal)
            .vertical_margin(get_margin(area.height, height))
            .horizontal_margin(get_margin(area.width, 70))
            .constraints([Constraint::Percentage(100)].as_ref())
            .split(area)[0];

        buf.merge(&Buffer::empty(area));

        // Render the main block
        let block = Block::default()
            .title(title)
            .title_alignment(Alignment::Center)
            .style(Style::default().bg(Color::Reset))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(crate::fx::shimmer_border_style());

        block.render(area, buf);

        let splits = Layout::default()
            .direction(Direction::Vertical)
            .vertical_margin(2)
            .horizontal_margin(2)
            .constraints(
                [
                    Constraint::Percentage(100),
                    Constraint::Length(1),
                ]
                .as_ref(),
            )
            .split(area);

        let area = Layout::default()
            .horizontal_margin(1)
            .constraints([Constraint::Percentage(100)].as_ref())
            .split(splits[0])[0];

        let widths = &[Constraint::Length(key_width), Constraint::Percentage(90)];

        Table::new(shown, widths)
            .header(
                Row::new(vec!["Key", "Description"])
                    .style(crate::theme::role::success())
                    .bottom_margin(1),
            )
            .column_spacing(1)
            .render(area, buf);

        // Footer: how to scroll, and whether there is more above/below.
        let footer = if max_scroll == 0 {
            String::new()
        } else {
            let above = if scroll > 0 { "↑ more above" } else { "" };
            let below = if scroll < max_scroll {
                "↓ more below"
            } else {
                ""
            };
            [above, "j/k to scroll", below]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        };

        Paragraph::new(footer)
            .style(role::dim())
            .alignment(Alignment::Center)
            .render(splits[1], buf);
    }
}

fn key_rows() -> Vec<HelpRow> {
    vec![
        HelpRow::Section("Navigation"),
        HelpRow::Entry("Space", "Show the room switcher"),
        HelpRow::Entry("j*", "Select one line down."),
        HelpRow::Entry("k*", "Select one line up."),
        HelpRow::Entry("Ctrl+d", "Select half a page down."),
        HelpRow::Entry("Ctrl+u", "Select half a page up."),
        HelpRow::Entry("G", "Select latest message."),
        HelpRow::Entry("/", "Search the current room"),
        HelpRow::Section("Messages"),
        HelpRow::Entry("i", "Compose a new message."),
        HelpRow::Entry(
            "I",
            "Create a new message directly in the external editor.",
        ),
        HelpRow::Entry(
            "Enter",
            "Open the selected message, or its thread if it has one.",
        ),
        HelpRow::Entry("Esc", "Leave the thread view."),
        HelpRow::Entry(
            "s",
            "Save the selected message (images, videos and audio).",
        ),
        HelpRow::Entry(
            "c",
            "Edit the selected message in the external editor.",
        ),
        HelpRow::Entry(
            "dd",
            "Delete the selected message (with confirmation).",
        ),
        HelpRow::Entry("t", "Retry sending a failed message."),
        HelpRow::Entry("r", "React to the selected message."),
        HelpRow::Entry("R", "Reply to the selected message."),
        HelpRow::Entry(
            "T",
            "Start (or open) a thread on the selected message.",
        ),
        HelpRow::Entry(
            "U",
            "Open the command prompt with the sender filled in.",
        ),
        HelpRow::Entry(
            "v",
            "View the selected message in the external editor.",
        ),
        HelpRow::Entry(
            "V",
            "View the room and its members in the external editor.",
        ),
        HelpRow::Entry("u", "Upload a file with an optional caption."),
        HelpRow::Entry(
            "p",
            "Paste an image from the clipboard with an optional caption.",
        ),
        HelpRow::Section("Rooms & sync"),
        HelpRow::Entry(
            "m",
            "Mute or unmute the current room (until restart).",
        ),
        HelpRow::Entry("Ctrl+r", "Retry the connection (reconnect)."),
        HelpRow::Entry(
            "Ctrl+l",
            "Refresh: fetch new messages from the server now.",
        ),
        HelpRow::Entry(
            "A",
            "Ambient mode: katakana rain with unread summary (any key exits).",
        ),
        HelpRow::Section("Help"),
        HelpRow::Entry(":", "Open the command prompt."),
        HelpRow::Entry("?", "Show this help; press again for commands."),
        HelpRow::Entry("", "* arrow keys are fine too."),
    ]
}

fn command_rows() -> Vec<HelpRow> {
    vec![
        HelpRow::Section("Sync"),
        HelpRow::Entry(":refresh", "Fetch new messages from the server now."),
        HelpRow::Section("Rooms"),
        HelpRow::Entry(":leave", "Leave the current room."),
        HelpRow::Entry(
            ":forget",
            "Leave the current room and forget its history.",
        ),
        HelpRow::Entry(":create", "Create a new room."),
        HelpRow::Entry(
            ":join",
            "Join a room: #alias, !id, or a name to search for.",
        ),
        HelpRow::Entry(
            ":dm",
            "Open a DM with a user (\"nocrypt\" skips encryption).",
        ),
        HelpRow::Section("People"),
        HelpRow::Entry(":invite", "Invite a user (bob, or @bob:example.com)."),
        HelpRow::Entry(
            ":ban",
            "Ban a user from the room, with an optional reason.",
        ),
        HelpRow::Entry(":unban", "Lift a user's ban."),
        HelpRow::Entry(
            ":kick",
            "Kick a user from the room, with an optional reason.",
        ),
        HelpRow::Entry(
            ":ignore",
            "Hide a user's messages, everywhere, from now on.",
        ),
        HelpRow::Entry(":unignore", "Stop ignoring a user."),
        HelpRow::Section("Session"),
        HelpRow::Entry(":verify", "Verify this client with your passphrase."),
        HelpRow::Entry(
            ":effects",
            "Toggle the wired effects (glitch, rain, shimmer).",
        ),
        HelpRow::Entry(
            ":qr",
            "Let another device log in by scanning a QR code.",
        ),
        HelpRow::Entry(":q", "Quit Cyberia."),
        HelpRow::Entry(":logout", "Log out, remove this session, and return to sign-in."),
        HelpRow::Entry("?", "Back to key bindings."),
    ]
}
