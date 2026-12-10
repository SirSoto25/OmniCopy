use crate::format::{format_bytes, format_eta, format_speed};
use crate::theme;
use iced::widget::{button, column, container, progress_bar, row, text};
use iced::{Element, Length, Subscription, Task, Theme};
use omnicopy_core::engine::{EngineEvent, EngineHandle, EntrySnapshot, TaskOutcome, spawn};
use omnicopy_core::model::{EntryId, EntryKind, EntryStatus, TaskId, TaskState, Totals};
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct App {
    engine: Option<EngineHandle>,
    pub state: AppState,
    fatal: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Poll,
    Start,
    Pause,
    Resume,
    Stop,
    Skip,
    ToggleVerify,
    PickSource,
    PickTarget,
    Tab(Tab),
    FilesScrolled(f32),
    RowSelected(EntryId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    FileList,
    Target,
    Options,
    Status,
    Log,
}

pub struct AppState {
    pub task: Option<TaskView>,
    pub file_scroll_y: f32,
    pub error: Option<String>,
    pub verify_after_copy: bool,
    pub tab: Tab,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            task: None,
            file_scroll_y: 0.0,
            error: None,
            verify_after_copy: true,
            tab: Tab::FileList,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskView {
    pub id: TaskId,
    pub state: TaskState,
    pub busy: bool,
    pub progress: f32,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
    pub files: Vec<FileRow>,
    pub totals: Totals,
}

impl Default for TaskView {
    fn default() -> Self {
        Self {
            id: 0,
            state: TaskState::Queued,
            busy: false,
            progress: 0.0,
            bytes_done: 0,
            bytes_total: 0,
            speed_bps: 0.0,
            eta_secs: None,
            files: Vec::new(),
            totals: Totals::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileRow {
    pub id: EntryId,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub status: EntryStatus,
    pub source_hash: Option<String>,
    pub target_hash: Option<String>,
    pub error: Option<String>,
}

impl From<EntrySnapshot> for FileRow {
    fn from(entry: EntrySnapshot) -> Self {
        Self {
            id: entry.id,
            path: entry.relative_path,
            kind: entry.kind,
            size: entry.size,
            status: entry.status,
            source_hash: entry.source_hash,
            target_hash: entry.target_hash,
            error: entry.error_message,
        }
    }
}

impl AppState {
    pub fn apply_event(&mut self, event: EngineEvent) {
        match event {
            EngineEvent::TaskCreated { task_id, state } => {
                self.task = Some(TaskView {
                    id: task_id,
                    state,
                    busy: !state.is_terminal(),
                    ..TaskView::default()
                });
            }
            EngineEvent::TaskStateChanged { task_id, state } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.state = state;
                    task.busy = !state.is_terminal();
                }
            }
            EngineEvent::EntriesLoaded { task_id, entries } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.files = entries.into_iter().map(FileRow::from).collect();
                }
            }
            EngineEvent::EntryUpdated { task_id, entry } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    let row = FileRow::from(entry);
                    if let Some(existing) = task.files.iter_mut().find(|item| item.id == row.id) {
                        *existing = row;
                    } else {
                        task.files.push(row);
                    }
                }
            }
            EngineEvent::Progress {
                task_id,
                bytes_done,
                bytes_total,
                speed_bps,
                eta_secs,
                ..
            } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.bytes_done = bytes_done;
                    task.bytes_total = bytes_total;
                    task.speed_bps = speed_bps;
                    task.eta_secs = eta_secs;
                    task.progress = if bytes_total > 0 {
                        (bytes_done as f32 / bytes_total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                }
            }
            EngineEvent::TaskFinished { task_id, outcome } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.state = match outcome {
                        TaskOutcome::Success | TaskOutcome::CompletedWithErrors => TaskState::Done,
                        TaskOutcome::Cancelled => TaskState::Cancelled,
                        TaskOutcome::Failed => TaskState::Failed,
                    };
                    task.busy = false;
                }
            }
            _ => {}
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        match open_engine() {
            Ok(engine) => Self {
                engine: Some(engine),
                state: initial_state(),
                fatal: None,
            },
            Err(error) => Self {
                engine: None,
                state: initial_state(),
                fatal: Some(error),
            },
        }
    }

    pub fn update(state: &mut Self, message: Message) -> Task<Message> {
        match message {
            Message::Poll => {
                if let Some(engine) = &state.engine {
                    for event in engine.drain_events(256) {
                        state.state.apply_event(event);
                    }
                }
            }
            Message::Start => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.start(task.id);
                }
            }
            Message::Pause => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.pause(task.id);
                }
            }
            Message::Resume => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.resume(task.id);
                }
            }
            Message::Stop => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.stop(task.id);
                }
            }
            Message::Skip => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.skip_current(task.id);
                }
            }
            Message::ToggleVerify => {
                state.state.verify_after_copy = !state.state.verify_after_copy;
            }
            Message::FilesScrolled(offset) => {
                state.state.file_scroll_y = offset;
            }
            Message::Tab(tab) => {
                state.state.tab = tab;
            }
            Message::RowSelected(_) | Message::PickSource | Message::PickTarget => {}
        }
        Task::none()
    }

    pub fn view(state: &Self) -> Element<'_, Message> {
        if let Some(fatal) = &state.fatal {
            return container(text(fatal.clone()))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into();
        }

        let sidebar = container(sidebar_view(&state.state))
            .width(240)
            .height(Length::Fill)
            .padding(12);
        let content: Element<'_, Message> = match state.state.tab {
            Tab::FileList => column![
                operation_panel(&state.state),
                crate::views::file_list::view(&state.state)
            ]
            .spacing(12)
            .height(Length::Fill)
            .into(),
            _ => container(text("This tab lands in M2")).padding(24).into(),
        };
        let main = column![tabs(), content]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(12);

        column![
            title_bar(&state.state),
            row![sidebar, main].height(Length::Fill)
        ]
        .spacing(0)
        .into()
    }

    pub fn subscription(_state: &Self) -> Subscription<Message> {
        iced::time::every(Duration::from_millis(100)).map(|_| Message::Poll)
    }

    pub fn theme(_state: &Self) -> Theme {
        theme::theme()
    }
}

fn initial_state() -> AppState {
    let mut state = AppState::default();
    if let Ok(raw) = std::env::var("OMNICOPY_FAKE_ROWS")
        && let Ok(count) = raw.parse::<usize>()
    {
        let files = (0..count)
            .map(|index| FileRow {
                id: index as i64,
                path: PathBuf::from(format!("fake/file-{index}.bin")),
                kind: EntryKind::File,
                size: 1024,
                status: EntryStatus::Pending,
                source_hash: None,
                target_hash: None,
                error: None,
            })
            .collect();
        state.task = Some(TaskView {
            id: 0,
            state: TaskState::Queued,
            files,
            ..TaskView::default()
        });
    }
    state
}

fn open_engine() -> Result<EngineHandle, String> {
    let dirs = directories::ProjectDirs::from("dev", "OmniCopy", "OmniCopy")
        .ok_or_else(|| "no data directory available".to_string())?;
    std::fs::create_dir_all(dirs.data_dir()).map_err(|error| error.to_string())?;
    let store =
        Store::open(&dirs.data_dir().join("omnicopy.db")).map_err(|error| error.to_string())?;
    spawn(store, Arc::new(SystemPlatform)).map_err(|error| error.to_string())
}

fn title_bar(state: &AppState) -> Element<'_, Message> {
    let status = match &state.task {
        Some(task) => format!(
            "{}  {:.1}%  {}",
            state_label(task.state),
            task.progress * 100.0,
            format_speed(task.speed_bps)
        ),
        None => "Ready".to_string(),
    };
    container(
        row![
            text("OmniCopy").size(20),
            text(status).size(13),
            text(format_eta(
                state.task.as_ref().and_then(|task| task.eta_secs)
            ))
            .size(13),
        ]
        .spacing(16),
    )
    .padding(12)
    .width(Length::Fill)
    .into()
}

fn sidebar_view(state: &AppState) -> Element<'_, Message> {
    let mut content = column![text("Tasks").size(14)].spacing(8);
    if let Some(task) = &state.task {
        content = content.push(
            container(
                column![
                    text(format!(
                        "{}  {:.0}%",
                        state_label(task.state),
                        task.progress * 100.0
                    )),
                    progress_bar(0.0..=1.0, task.progress),
                    text(format!(
                        "{} / {}",
                        format_bytes(task.bytes_done),
                        format_bytes(task.bytes_total)
                    ))
                    .size(12),
                ]
                .spacing(6),
            )
            .padding(8),
        );
    } else {
        content = content.push(text("No tasks yet").size(12));
    }
    content.into()
}

fn tabs() -> Element<'static, Message> {
    row![
        button(text("File List")).on_press(Message::Tab(Tab::FileList)),
        button(text("Target")),
        button(text("Options")),
        button(text("Status")),
        button(text("Log")),
    ]
    .spacing(6)
    .into()
}

fn operation_panel(state: &AppState) -> Element<'_, Message> {
    let Some(task) = &state.task else {
        return container(text("Choose a source and a target to start copying."))
            .padding(24)
            .into();
    };
    column![
        text(state_label(task.state)).size(16),
        progress_bar(0.0..=1.0, task.progress),
        row![
            text(format!("{:.1}%", task.progress * 100.0)),
            text(format!(
                "{} / {}",
                format_bytes(task.bytes_done),
                format_bytes(task.bytes_total)
            )),
            text(format_speed(task.speed_bps)),
            text(format_eta(task.eta_secs)),
        ]
        .spacing(16),
        row![
            button("Start").on_press(Message::Start),
            button("Pause").on_press(Message::Pause),
            button("Resume").on_press(Message::Resume),
            button("Stop").on_press(Message::Stop),
            button("Skip").on_press(Message::Skip),
        ]
        .spacing(8),
        button(if state.verify_after_copy {
            "Verify: on"
        } else {
            "Verify: off"
        })
        .on_press(Message::ToggleVerify),
    ]
    .spacing(12)
    .padding(16)
    .into()
}

fn state_label(state: TaskState) -> &'static str {
    match state {
        TaskState::Queued => "Queued",
        TaskState::Scanning => "Scanning",
        TaskState::Running => "Copying",
        TaskState::Paused => "Paused",
        TaskState::Stopping => "Stopping",
        TaskState::Verifying => "Verifying",
        TaskState::Done => "Done",
        TaskState::Failed => "Failed",
        TaskState::Cancelled => "Cancelled",
    }
}
