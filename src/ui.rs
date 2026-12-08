use crate::SortField;
use crate::config::CustomCommand;
use ansi_to_tui::IntoText;
use pueue_lib::state::State;
use pueue_lib::task::{Task, TaskResult, TaskStatus};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, Borders, Cell, Clear, Paragraph, Row, Scrollbar, ScrollbarOrientation,
        ScrollbarState, Table, TableState, Wrap,
    },
};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

pub fn status_display(status: &TaskStatus) -> String {
    match status {
        TaskStatus::Locked { .. } => "Locked".to_string(),
        TaskStatus::Stashed { .. } => "Stashed".to_string(),
        TaskStatus::Queued { .. } => "Queued".to_string(),
        TaskStatus::Running { .. } => "Running".to_string(),
        TaskStatus::Paused { .. } => "Paused".to_string(),
        TaskStatus::Done { result, .. } => match result {
            TaskResult::Success => "Success".to_string(),
            TaskResult::Failed(code) => format!("Failed ({})", code),
            TaskResult::Killed => "Killed".to_string(),
            TaskResult::Errored => "Errored".to_string(),
            TaskResult::DependencyFailed => "Dependency Failed".to_string(),
            _ => "Done".to_string(),
        },
    }
}

pub struct FormattedTask<'a> {
    pub id: String,
    pub status: String,
    pub command: String,
    pub path: String,
    pub end: String,
    pub duration: String,
    pub full_command: &'a str,
    pub full_path: String,
    pub group: &'a str,
    pub label: Option<&'a str>,
}

impl<'a> FormattedTask<'a> {
    pub fn matches_filter(&self, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        let filter = filter.to_lowercase();
        self.id.to_lowercase().contains(&filter)
            || self.status.to_lowercase().contains(&filter)
            || self.command.to_lowercase().contains(&filter)
            || self.path.to_lowercase().contains(&filter)
    }
}

pub fn format_task<'a>(id: usize, task: &'a Task, now: &jiff::Timestamp) -> FormattedTask<'a> {
    let (start, end) = task.start_and_end();
    let duration_str = if let Some(start) = start {
        let start_ts = jiff::Timestamp::from_second(start.timestamp()).unwrap();
        let end_ts = end
            .map(|e| jiff::Timestamp::from_second(e.timestamp()).unwrap())
            .unwrap_or_else(|| *now);
        let duration = end_ts.duration_since(start_ts);

        if duration.as_secs() < 60 {
            format!("{}s", duration.as_secs())
        } else if duration.as_secs() < 3600 {
            format!("{}m {}s", duration.as_secs() / 60, duration.as_secs() % 60)
        } else {
            format!(
                "{}h {}m",
                duration.as_secs() / 3600,
                (duration.as_secs() % 3600) / 60
            )
        }
    } else {
        "-".to_string()
    };

    let end_str = if let Some(end_time) = end {
        let end_ts = jiff::Timestamp::from_second(end_time.timestamp()).unwrap();
        let end_zoned = end_ts.to_zoned_datetime(jiff::tz::TimeZone::system());
        let now_zoned = now.to_zoned_datetime(jiff::tz::TimeZone::system());
        if end_zoned.date() == now_zoned.date() {
            format!("{:02}:{:02}", end_zoned.hour(), end_zoned.minute())
        } else {
            format!("{}", end_zoned.date())
        }
    } else {
        "-".to_string()
    };

    let command_basename = Path::new(&task.command)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&task.command)
        .to_string();

    FormattedTask {
        id: id.to_string(),
        status: status_display(&task.status),
        command: command_basename,
        path: task
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|name| format!("{}/", name))
            .unwrap_or_else(|| task.path.to_string_lossy().into_owned()),
        end: end_str,
        duration: duration_str,
        full_command: &task.command,
        full_path: task.path.to_string_lossy().into_owned(),
        group: &task.group,
        label: task.label.as_deref(),
    }
}

/// helper function to create a centered rect using up certain percentage of the available rect `r`
pub(crate) fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

pub struct UiState<'a> {
    pub state: &'a Option<State>,
    pub table_state: &'a mut TableState,
    pub task_ids: &'a [usize],
    pub now: jiff::Timestamp,
    pub show_details: bool,
    pub filter_text: &'a str,
    pub input_mode: bool,
    pub sort_mode: bool,
    pub sort_field: SortField,
    pub log_view: Option<(&'a str, u16)>,
    pub connection_error: Option<&'a str>,
    pub error_modal: Option<&'a str>,
    pub selected_task_ids: &'a HashSet<usize>,
    pub help_mode: bool,
    pub help_scroll_offset: u16,
    pub custom_commands: &'a BTreeMap<String, CustomCommand>,
    pub config_path: Option<&'a std::path::Path>,
}

pub fn build_help_text(
    custom_commands: &BTreeMap<String, CustomCommand>,
    config_path: Option<&Path>,
) -> String {
    let mut help_text = String::new();
    help_text.push_str("Navigation\n");
    help_text.push_str("  j/↓       Move down\n");
    help_text.push_str("  k/↑       Move up\n");
    help_text.push_str("  PgUp/PgDn Page up/down\n");
    help_text.push_str("  Home/End  First/last task\n");
    help_text.push_str("\nActions\n");
    help_text.push_str("  r         Run/restart task(s)\n");
    help_text.push_str("  p         Pause task(s)\n");
    help_text.push_str("  x         Kill task(s)\n");
    help_text.push_str("  Enter     View task logs\n");
    help_text.push_str("  Backspace Remove task(s)\n");
    help_text.push_str("  Space     Toggle selection\n");
    help_text.push_str("  ?         Show this help\n");
    help_text.push_str("\nOther\n");
    help_text.push_str("  Ctrl+a    Select all tasks\n");
    help_text.push_str("  d         Show task details\n");
    help_text.push_str("  f         Filter tasks\n");
    help_text.push_str("  s         Sort tasks\n");
    help_text.push_str("  c         Edit config file\n");
    help_text.push_str("  q         Quit\n");
    help_text.push_str("  Esc       Clear selection/filter\n");

    if !custom_commands.is_empty() {
        help_text.push_str("\nCustom Commands\n");
        for (name, cmd) in custom_commands {
            help_text.push_str(&format!("  {:10} {}\n", cmd.key, name));
        }
    }

    if let Some(path) = config_path {
        help_text.push_str(&format!("\nConfig: {}", path.display()));
    }

    help_text
}

pub(crate) fn help_modal_line_count(
    custom_commands: &BTreeMap<String, CustomCommand>,
    config_path: Option<&Path>,
    content_width: u16,
    content_height: u16,
) -> u16 {
    let help_text = build_help_text(custom_commands, config_path);
    let width = content_width.max(1);
    let paragraph = Paragraph::new(help_text).wrap(Wrap { trim: false });
    let mut line_count = paragraph.line_count(width) as u16;

    if line_count > content_height && width > 1 {
        // Account for the scrollbar column overwriting the last text column.
        line_count = paragraph.line_count(width.saturating_sub(1)) as u16;
    }

    line_count
}

/// Use the same visible text for rendering and scroll calculations. Parse the full
/// accumulated log so styles (and escape sequences) can span stream chunks.
pub(crate) fn log_text(logs: &str) -> Text<'static> {
    // Preserve the log viewer's existing fixed-width tab expansion.
    let logs = logs.replace('\t', "        ");
    logs.into_text().unwrap_or_else(|_| Text::raw(logs))
}

pub fn draw(f: &mut Frame, ui_state: &mut UiState) {
    if let Some((logs, scroll_offset)) = ui_state.log_view {
        let size = f.area();
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Task Log (Esc to close) ");

        let p = Paragraph::new(log_text(logs))
            .block(block)
            .wrap(Wrap { trim: false })
            .scroll((scroll_offset, 0)); // (y, x)

        f.render_widget(p, size);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(3),
                Constraint::Min(0),
                Constraint::Length(3),
            ]
            .as_ref(),
        )
        .split(f.area());

    let title_block = Block::default()
        .borders(Borders::ALL)
        .title(" Pui - Pueue TUI ");
    let title = Paragraph::new(
        "r: Run | p: Pause | x: Kill | Enter: Logs | Backspace: Remove | Space: Select | ?: Help",
    )
    .block(title_block);
    f.render_widget(title, chunks[0]);

    // Use full width for the table (chunks[1])
    let table_area = chunks[1];

    if let Some(s) = &ui_state.state {
        let rows: Vec<Row> = ui_state
            .task_ids
            .iter()
            .filter_map(|id| s.tasks.get(id).map(|task| (*id, task)))
            .map(|(id, task)| {
                let ft = format_task(id, task, &ui_state.now);
                let style = if ft.status == "Running" || ft.status == "Success" {
                    Style::default().fg(Color::Green)
                } else if ft.status.starts_with("Failed")
                    || ft.status == "Errored"
                    || ft.status == "Killed"
                {
                    Style::default().fg(Color::Red)
                } else if ft.status == "Queued" {
                    Style::default().fg(Color::Yellow)
                } else if ft.status == "Paused" {
                    Style::default().fg(Color::Blue)
                } else {
                    Style::default().fg(Color::DarkGray)
                };

                // Selection indicator: * for selected, empty for unselected
                let indicator = if ui_state.selected_task_ids.contains(&id) {
                    "*"
                } else {
                    " "
                };

                Row::new(vec![
                    Cell::from(indicator),
                    Cell::from(ft.id),
                    Cell::from(ft.path),
                    Cell::from(ft.command),
                    Cell::from(ft.end),
                    Cell::from(ft.duration),
                    Cell::from(ft.status),
                ])
                .style(style)
            })
            .collect();

        let header = Row::new(vec![
            " ",
            "Id",
            "Path suffix",
            "Command",
            "End",
            "Duration",
            "Status",
        ])
        .style(
            Style::default()
                .add_modifier(Modifier::BOLD)
                .fg(Color::Cyan),
        );

        let widths = [
            Constraint::Length(1),      // Select indicator
            Constraint::Length(4),      // Id
            Constraint::Percentage(50), // Path
            Constraint::Percentage(50), // Command
            Constraint::Length(10),     // End
            Constraint::Length(10),     // Duration
            Constraint::Length(12),     // Status
        ];

        let task_table = Table::new(rows, widths)
            .header(header)
            .block(Block::default().borders(Borders::ALL).title(" Tasks "))
            .row_highlight_style(
                Style::default()
                    .add_modifier(Modifier::BOLD)
                    .bg(Color::Rgb(50, 50, 50)),
            )
            .highlight_symbol(">> ");

        f.render_stateful_widget(task_table, table_area, ui_state.table_state);

        // Calculate visible rows: height - 2 (top/bottom borders) - 1 (header)
        let visible_rows = table_area.height.saturating_sub(3) as usize;
        if ui_state.task_ids.len() > visible_rows {
            let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(Some("↑"))
                .end_symbol(Some("↓"));
            let mut scrollbar_state = ScrollbarState::new(ui_state.task_ids.len())
                .viewport_content_length(visible_rows)
                .position(ui_state.table_state.selected().unwrap_or(0));

            f.render_stateful_widget(scrollbar, table_area, &mut scrollbar_state);
        }

        // Task Details Popup
        if ui_state.show_details {
            let selected_id = ui_state
                .table_state
                .selected()
                .and_then(|i| ui_state.task_ids.get(i));

            let details_text = if let Some(id) = selected_id {
                if let Some(task) = s.tasks.get(id) {
                    let ft = format_task(*id, task, &ui_state.now);

                    let mut details = format!(
                        "ID: {}\nStatus: {}\nCommand: {}\nPath: {}\nEnd: {}\nDuration: {}\nGroup: {}\n",
                        ft.id, ft.status, ft.command, ft.path, ft.end, ft.duration, ft.group
                    );
                    if let Some(label) = ft.label {
                        details.push_str(&format!("Label: {}\n", label));
                    }
                    details.push_str(&format!(
                        "\nFull Command: {}\nFull Path: {}\n",
                        ft.full_command, ft.full_path
                    ));
                    details
                } else {
                    "Task not found".to_string()
                }
            } else {
                "No task selected".to_string()
            };

            let area = centered_rect(60, 60, f.area());
            f.render_widget(Clear, area); // Clear the background

            let details_block = Paragraph::new(details_text)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Details (Esc to close) "),
                )
                .wrap(Wrap { trim: false });
            f.render_widget(details_block, area);
        }
    } else {
        let loading = Paragraph::new("Loading state from Pueue...")
            .block(Block::default().borders(Borders::ALL).title(" Tasks "));
        f.render_widget(loading, table_area);
    }

    let footer_content: Line = if let Some(error) = ui_state.connection_error {
        Line::from(error).style(Style::default().fg(Color::Red))
    } else if ui_state.sort_mode {
        // Build sort options with highlighting for currently selected field
        let highlight = Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD);
        let normal = Style::default();

        let id_style = if ui_state.sort_field == SortField::Id {
            highlight
        } else {
            normal
        };
        let status_style = if ui_state.sort_field == SortField::Status {
            highlight
        } else {
            normal
        };
        let command_style = if ui_state.sort_field == SortField::Command {
            highlight
        } else {
            normal
        };
        let path_style = if ui_state.sort_field == SortField::Path {
            highlight
        } else {
            normal
        };

        Line::from(vec![
            Span::raw("Sort by: "),
            Span::raw("[").style(id_style),
            Span::raw("i").style(id_style.add_modifier(Modifier::UNDERLINED)),
            Span::raw("]d").style(id_style),
            Span::raw(" | "),
            Span::raw("[").style(status_style),
            Span::raw("s").style(status_style.add_modifier(Modifier::UNDERLINED)),
            Span::raw("]tatus").style(status_style),
            Span::raw(" | "),
            Span::raw("[").style(command_style),
            Span::raw("c").style(command_style.add_modifier(Modifier::UNDERLINED)),
            Span::raw("]ommand").style(command_style),
            Span::raw(" | "),
            Span::raw("[").style(path_style),
            Span::raw("p").style(path_style.add_modifier(Modifier::UNDERLINED)),
            Span::raw("]ath").style(path_style),
            Span::raw(" | Esc: cancel"),
        ])
    } else if ui_state.input_mode {
        Line::from(format!("Filter: {}_ (Esc to clear)", ui_state.filter_text))
    } else if !ui_state.filter_text.is_empty() {
        Line::from(format!("Filter: {} (Esc to clear)", ui_state.filter_text))
    } else if !ui_state.selected_task_ids.is_empty() {
        Line::from(format!(
            "{} selected (Esc to clear)",
            ui_state.selected_task_ids.len()
        ))
    } else {
        Line::from("Connected to Pueue daemon")
    };

    let footer = Paragraph::new(footer_content).block(Block::default().borders(Borders::ALL));
    f.render_widget(footer, chunks[2]);

    // Help modal
    if ui_state.help_mode {
        let area = centered_rect(70, 80, f.area());
        f.render_widget(Clear, area);

        let help_text = build_help_text(ui_state.custom_commands, ui_state.config_path);
        let content_width = area.width.saturating_sub(2).max(1);
        let content_height = area.height.saturating_sub(2);
        let line_count = help_modal_line_count(
            ui_state.custom_commands,
            ui_state.config_path,
            content_width,
            content_height,
        );

        let help_block = Paragraph::new(help_text)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Key Bindings (? or Esc to close) "),
            )
            .wrap(Wrap { trim: false })
            .scroll((ui_state.help_scroll_offset, 0));
        f.render_widget(help_block, area);

        if line_count > content_height {
            let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(Some("↑"))
                .end_symbol(Some("↓"));
            let line_count = line_count as usize;
            let max_offset = line_count.saturating_sub(content_height as usize);
            // Map scroll offset to full content range so the thumb reaches both ends.
            // This is needed because help_scroll_offset is a top-of-viewport index,
            // while the scrollbar thumb position expects a position within the full content range.
            // Passing the raw offset means the thumb never reaches the bottom.
            // So we map offset from [0..max_offset] to [0..line_count-1]
            // The task table doesn't need this because it uses the selected row index.
            let position = if max_offset == 0 || line_count <= 1 {
                0
            } else {
                let scaled = (ui_state.help_scroll_offset as usize)
                    .saturating_mul(line_count.saturating_sub(1))
                    / max_offset;
                scaled.min(line_count.saturating_sub(1))
            };
            let mut scrollbar_state = ScrollbarState::new(line_count)
                .viewport_content_length(content_height as usize)
                .position(position);
            // rnender scrollbar within the help modal border
            let scrollbar_area = area.inner(Margin {
                vertical: 1,
                horizontal: 1,
            });
            f.render_stateful_widget(scrollbar, scrollbar_area, &mut scrollbar_state);
        }
    }

    // Error modal (takes priority over everything else)
    if let Some(error) = ui_state.error_modal {
        let area = centered_rect(60, 20, f.area());
        f.render_widget(Clear, area);

        let error_block = Paragraph::new(error)
            .style(Style::default().fg(Color::Red))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Error (Esc to dismiss) ")
                    .border_style(Style::default().fg(Color::Red)),
            )
            .wrap(Wrap { trim: false });
        f.render_widget(error_block, area);
    }
}
