use crate::app::{AppState, ColumnWidths, FileRow, Message};
use crate::format::format_bytes;
use crate::virtual_list::{OVERSCAN, ROW_HEIGHT, visible_range};
use iced::widget::text::Wrapping;
use iced::widget::{button, checkbox, column, container, mouse_area, row, scrollable, space, text};
use iced::{Alignment, Background, Color, Element, Length};
use omnicopy_core::model::EntryStatus;

pub const FILE_LIST_SCROLL_ID: &str = "omnicopy-file-list";

const COLUMN_GAP: f32 = 6.0;
const GAPS_TOTAL: f32 = COLUMN_GAP * 4.0;
const ROW_PADDING: f32 = 8.0;
const SCROLLBAR_ALLOWANCE: f32 = 14.0;
const MIN_PATH_WIDTH: f32 = 90.0;

const VERIFIED_GREEN: Color = Color {
    r: 0.36,
    g: 0.86,
    b: 0.58,
    a: 1.0,
};
const ERROR_RED: Color = Color {
    r: 0.96,
    g: 0.42,
    b: 0.42,
    a: 1.0,
};
const INFO_BLUE: Color = Color {
    r: 0.55,
    g: 0.78,
    b: 1.0,
    a: 1.0,
};

pub fn view(state: &AppState) -> Element<'_, Message> {
    iced::widget::responsive(move |size| file_list_view(state, size.width)).into()
}

fn file_list_view(state: &AppState, available_width: f32) -> Element<'_, Message> {
    let widths = state.column_widths;
    let fixed = widths.status + widths.source_hash + widths.target_hash + widths.size;
    let path_width = (available_width - fixed - GAPS_TOTAL - ROW_PADDING - SCROLLBAR_ALLOWANCE)
        .max(MIN_PATH_WIDTH);
    let total = state
        .task
        .as_ref()
        .map(|task| task.files.len())
        .unwrap_or(0);
    let range = visible_range(
        state.file_scroll_y,
        state.viewport_h,
        ROW_HEIGHT,
        total,
        OVERSCAN,
    );

    let mut body = column![].spacing(0);
    if range.start > 0 {
        body = body.push(space().height(range.start as f32 * ROW_HEIGHT));
    }
    if let Some(task) = &state.task {
        for file in task.files.get(range.clone()).unwrap_or(&[]) {
            body = body.push(file_row(
                file,
                widths,
                path_width,
                state.selected_entry == Some(file.id),
            ));
        }
    }
    if range.end < total {
        body = body.push(space().height((total - range.end) as f32 * ROW_HEIGHT));
    }

    let header = container(
        row![
            header_cell("Status", widths.status),
            resizer(0),
            header_cell("Path", path_width),
            resizer(1),
            header_cell("Source hash", widths.source_hash),
            resizer(2),
            header_cell("Target hash", widths.target_hash),
            resizer(3),
            header_cell("Size", widths.size),
        ]
        .spacing(0)
        .align_y(Alignment::Center),
    )
    .padding(4)
    .width(Length::Fill);

    let controls = row![
        checkbox(state.auto_scroll).on_toggle(|_| Message::ToggleAutoScroll),
        text("Follow current file").size(11),
        button("Reset columns").on_press(Message::ResetColumnWidths),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut content = column![
        controls,
        header,
        scrollable(body)
            .id(FILE_LIST_SCROLL_ID)
            .on_scroll(|viewport| Message::FilesScrolled {
                offset: viewport.absolute_offset().y,
                viewport_h: viewport.bounds().height,
            })
            .height(Length::Fill)
    ]
    .spacing(4)
    .height(Length::Fill);

    if let Some(file) = state
        .selected_entry
        .and_then(|id| state.task.as_ref()?.files.iter().find(|file| file.id == id))
    {
        content = content.push(detail_panel(file));
    }

    content.into()
}

fn header_cell(label: &'static str, width: f32) -> Element<'static, Message> {
    container(text(label).size(12).wrapping(Wrapping::None))
        .width(width)
        .clip(true)
        .into()
}

fn resizer(column: usize) -> Element<'static, Message> {
    let line = container(space())
        .width(1)
        .height(16)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.6, 0.63, 0.7, 0.55))),
            ..Default::default()
        });
    let handle = container(line)
        .width(COLUMN_GAP)
        .height(20)
        .center_x(Length::Fill)
        .center_y(Length::Fill);
    mouse_area(handle)
        .on_press(Message::ColumnResizeStart(column))
        .on_double_click(Message::ResetColumnWidths)
        .interaction(iced::mouse::Interaction::ResizingColumn)
        .into()
}

fn gap() -> Element<'static, Message> {
    space().width(COLUMN_GAP).into()
}

fn cell(content: String, width: f32, size: f32, color: Option<Color>) -> Element<'static, Message> {
    let mut label = text(content).size(size).wrapping(Wrapping::None);
    if let Some(color) = color {
        label = label.color(color);
    }
    container(label).width(width).clip(true).into()
}

fn ellipsis(value: &str, width: f32, size: f32) -> String {
    let usable = (width - 10.0).max(0.0);
    let per_char = (size * 0.60).max(1.0);
    let max_chars = (usable / per_char).floor() as usize;
    if max_chars == 0 {
        return String::new();
    }
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = value.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn status_display(status: EntryStatus) -> (&'static str, Option<Color>) {
    match status {
        EntryStatus::Verified => ("✓ verified", Some(VERIFIED_GREEN)),
        EntryStatus::Copied => ("ok copied", Some(INFO_BLUE)),
        EntryStatus::Tested => ("✓ checked", Some(VERIFIED_GREEN)),
        EntryStatus::Moved => ("→ moved", Some(INFO_BLUE)),
        EntryStatus::Reading | EntryStatus::Writing => ("...", Some(INFO_BLUE)),
        EntryStatus::Skipped => ("» skipped", Some(Color::from_rgb(0.7, 0.72, 0.78))),
        EntryStatus::Error | EntryStatus::ScanError => ("! error", Some(ERROR_RED)),
        EntryStatus::Mismatch => ("✗ mismatch", Some(ERROR_RED)),
        EntryStatus::Partial => ("± partial", Some(Color::from_rgb(0.95, 0.75, 0.3))),
        EntryStatus::Deleted => ("x deleted", None),
        EntryStatus::Pending => ("-", None),
    }
}

fn file_row(
    file: &FileRow,
    widths: ColumnWidths,
    path_width: f32,
    selected: bool,
) -> Element<'_, Message> {
    let path = match &file.error {
        Some(error) => format!("{}  -  {error}", file.path.display()),
        None => file
            .dest_path
            .as_ref()
            .unwrap_or(&file.path)
            .display()
            .to_string(),
    };
    let source_hash = file.source_hash.clone().unwrap_or_else(|| "-".to_string());
    let target_hash = file.target_hash.clone().unwrap_or_else(|| "-".to_string());
    let (status_label, status_color) = status_display(file.status);
    let verified = file.status == EntryStatus::Verified;
    let cells = row![
        cell(
            ellipsis(status_label, widths.status, 11.0),
            widths.status,
            11.0,
            status_color,
        ),
        gap(),
        cell(ellipsis(&path, path_width, 12.0), path_width, 12.0, None),
        gap(),
        cell(
            ellipsis(&source_hash, widths.source_hash, 11.0),
            widths.source_hash,
            11.0,
            None,
        ),
        gap(),
        cell(
            ellipsis(&target_hash, widths.target_hash, 11.0),
            widths.target_hash,
            11.0,
            verified.then_some(VERIFIED_GREEN),
        ),
        gap(),
        cell(
            ellipsis(&format_bytes(file.size), widths.size, 11.0),
            widths.size,
            11.0,
            None,
        ),
    ]
    .spacing(0)
    .align_y(Alignment::Center);
    let background = if selected {
        Some(Background::Color(Color::from_rgba(
            0.231, 0.510, 0.965, 0.22,
        )))
    } else if verified {
        Some(Background::Color(Color::from_rgba(0.20, 0.75, 0.45, 0.14)))
    } else {
        None
    };
    let row_container = container(cells)
        .height(ROW_HEIGHT)
        .padding(4)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background,
            ..Default::default()
        });
    mouse_area(row_container)
        .on_press(Message::RowSelected(file.id))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

fn detail_panel(file: &FileRow) -> Element<'_, Message> {
    let (label, color) = status_display(file.status);
    let mut status = text(label).size(12);
    if let Some(color) = color {
        status = status.color(color);
    }
    let mut content = column![
        row![
            text("Selected").size(12),
            text(file.path.display().to_string())
                .size(12)
                .width(Length::Fill),
            status,
        ]
        .spacing(8),
        row![
            text("Source hash").width(90).size(11),
            text(file.source_hash.clone().unwrap_or_else(|| "-".to_string())).size(11),
        ]
        .spacing(8),
        row![
            text("Target hash").width(90).size(11),
            text(file.target_hash.clone().unwrap_or_else(|| "-".to_string())).size(11),
        ]
        .spacing(8),
    ]
    .spacing(4);
    if let Some(error) = &file.error {
        content = content.push(text(error.clone()).size(11));
    }
    container(content).padding(8).width(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsis_keeps_short_text_and_truncates_long_text() {
        assert_eq!(ellipsis("abc", 120.0, 11.0), "abc");
        let shortened = ellipsis(&"a".repeat(64), 120.0, 11.0);
        assert!(shortened.ends_with('…'));
        assert!(shortened.chars().count() < 64);
    }

    #[test]
    fn verified_status_is_visually_marked() {
        let (label, color) = status_display(EntryStatus::Verified);
        assert!(label.contains("verified"));
        assert_eq!(color, Some(VERIFIED_GREEN));
        let (mismatch, mismatch_color) = status_display(EntryStatus::Mismatch);
        assert!(mismatch.contains("mismatch"));
        assert_eq!(mismatch_color, Some(ERROR_RED));
    }
}
