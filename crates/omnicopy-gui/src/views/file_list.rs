use crate::app::{AppState, FileRow, Message};
use crate::format::format_bytes;
use crate::virtual_list::{OVERSCAN, ROW_HEIGHT, visible_range};
use iced::widget::{column, container, row, scrollable, space, text};
use iced::{Alignment, Element, Length};
use omnicopy_core::model::EntryStatus;

pub fn view(state: &AppState) -> Element<'_, Message> {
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
            body = body.push(file_row(file));
        }
    }
    if range.end < total {
        body = body.push(space().height((total - range.end) as f32 * ROW_HEIGHT));
    }

    let header = container(
        row![
            text("Status").width(60).size(12),
            text("Path").width(Length::Fill).size(12),
            text("Source hash").width(220).size(12),
            text("Target hash").width(220).size(12),
            text("Size").width(90).size(12),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(4)
    .width(Length::Fill);

    column![
        header,
        scrollable(body)
            .on_scroll(|viewport| Message::FilesScrolled {
                offset: viewport.absolute_offset().y,
                viewport_h: viewport.bounds().height,
            })
            .height(Length::Fill)
    ]
    .spacing(4)
    .height(Length::Fill)
    .into()
}

fn file_row(file: &FileRow) -> Element<'_, Message> {
    let path = match &file.error {
        Some(error) => format!("{}  -  {error}", file.path.display()),
        None => file
            .dest_path
            .as_ref()
            .unwrap_or(&file.path)
            .display()
            .to_string(),
    };
    container(
        row![
            text(status_glyph(file.status)).width(60).size(13),
            text(path).width(Length::Fill).size(12),
            text(file.source_hash.clone().unwrap_or_else(|| "-".to_string()))
                .width(220)
                .size(11),
            text(file.target_hash.clone().unwrap_or_else(|| "-".to_string()))
                .width(220)
                .size(11),
            text(format_bytes(file.size)).width(90).size(11),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .height(ROW_HEIGHT)
    .padding(4)
    .width(Length::Fill)
    .into()
}

fn status_glyph(status: EntryStatus) -> &'static str {
    match status {
        EntryStatus::Pending => "-",
        EntryStatus::Reading | EntryStatus::Writing => "...",
        EntryStatus::Copied | EntryStatus::Tested => "ok",
        EntryStatus::Verified => "ok ok",
        EntryStatus::Moved => "->",
        EntryStatus::Skipped => ">>",
        EntryStatus::Error | EntryStatus::ScanError => "!",
        EntryStatus::Deleted => "x",
        EntryStatus::Mismatch => "!=",
        EntryStatus::Partial => "1/2",
    }
}
