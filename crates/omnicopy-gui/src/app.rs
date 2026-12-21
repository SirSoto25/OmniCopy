use crate::format::{format_bytes, format_eta, format_speed};
use crate::single_instance::{InstanceLock, LockError};
use crate::theme;
use crate::views::file_list::FILE_LIST_SCROLL_ID;
use crate::virtual_list::ROW_HEIGHT;
use iced::widget::{
    button, checkbox, column, container, progress_bar, row, scrollable, space, text,
};
use iced::{Alignment, Background, Border, Element, Length, Subscription, Task, Theme};
use omnicopy_core::checksum::{extension_for, parse_from_clipboard};
use omnicopy_core::engine::{
    ConflictFile, EngineEvent, EngineHandle, EntrySnapshot, TaskOutcome, TaskSummary,
    WorkerProgress, spawn,
};
use omnicopy_core::model::{
    ConflictPolicy, EntryId, EntryKind, EntryStatus, HashAlgorithm, NewTask, OnFinish, PathMode,
    Preferences, TaskId, TaskKind, TaskState, Totals, UiTheme,
};
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::report::ReportFormat;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct App {
    engine: Option<EngineHandle>,
    _instance: Option<InstanceLock>,
    pub state: AppState,
    fatal: Option<String>,
    finish_acted: bool,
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
    SelectTask(TaskId),
    DeleteTask(TaskId),
    CancelTask(TaskId),
    ClearHistory,
    CycleThreads,
    CycleHash,
    CycleHistory,
    CycleConflict,
    CycleOnFinish,
    UseTarget(PathBuf),
    AddFavorite(PathBuf),
    RemoveFavorite(PathBuf),
    ResolveConflict {
        policy: ConflictPolicy,
        apply_to_all: bool,
    },
    RetryFailed,
    ExportReport,
    TestSources,
    VerifyTask,
    SaveChecksums,
    VerifyFromClipboard,
    ClipboardRead {
        task_id: TaskId,
        text: String,
    },
    SavePreferences,
    ToggleOperation,
    ColumnResizeStart(usize),
    ColumnResizeMove(f32),
    ColumnResizeEnd,
    ResetColumnWidths,
    ToggleAutoScroll,
    FilesScrolled {
        offset: f32,
        viewport_h: f32,
    },
    RowSelected(EntryId),
    SystemThemeChanged(iced::theme::Mode),
    ToggleTheme,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnWidths {
    pub status: f32,
    pub source_hash: f32,
    pub target_hash: f32,
    pub size: f32,
}

impl Default for ColumnWidths {
    fn default() -> Self {
        Self {
            status: 96.0,
            source_hash: 170.0,
            target_hash: 170.0,
            size: 86.0,
        }
    }
}

impl ColumnWidths {
    pub fn apply_drag(&mut self, column: usize, delta: f32) {
        match column {
            0 => self.status = (self.status + delta).clamp(64.0, 260.0),
            1 => self.source_hash = (self.source_hash - delta).clamp(64.0, 720.0),
            2 => self.source_hash = (self.source_hash + delta).clamp(64.0, 720.0),
            3 => self.target_hash = (self.target_hash + delta).clamp(64.0, 720.0),
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    FileList,
    Target,
    Options,
    Status,
    Log,
    About,
}

pub struct AppState {
    pub task: Option<TaskView>,
    pub file_scroll_y: f32,
    pub error: Option<String>,
    pub verify_after_copy: bool,
    pub tab: Tab,
    pub source: Option<PathBuf>,
    pub target: Option<PathBuf>,
    pub viewport_h: f32,
    pub tasks: Vec<TaskSummary>,
    pub selected: Option<TaskId>,
    pub preferences: Preferences,
    pub preferences_draft: Preferences,
    pub conflict: Option<ConflictView>,
    pub test_mode: bool,
    pub favorites: Vec<PathBuf>,
    pub recents: Vec<PathBuf>,
    pub last_outcome: Option<TaskOutcome>,
    pub queue_idle: bool,
    pub operation: TaskKind,
    pub column_widths: ColumnWidths,
    pub resizing_column: Option<usize>,
    pub resize_last_x: Option<f32>,
    pub auto_scroll: bool,
    pub expected_scroll: Option<f32>,
    pub follow_entry: Option<EntryId>,
    pub selected_entry: Option<EntryId>,
    pub system_dark: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            task: None,
            file_scroll_y: 0.0,
            error: None,
            verify_after_copy: true,
            tab: Tab::FileList,
            source: None,
            target: None,
            viewport_h: 600.0,
            tasks: Vec::new(),
            selected: None,
            preferences: Preferences::default(),
            preferences_draft: Preferences::default(),
            conflict: None,
            test_mode: false,
            queue_idle: false,
            favorites: Vec::new(),
            recents: Vec::new(),
            last_outcome: None,
            operation: TaskKind::Copy,
            column_widths: ColumnWidths::default(),
            resizing_column: None,
            resize_last_x: None,
            auto_scroll: true,
            expected_scroll: None,
            follow_entry: None,
            selected_entry: None,
            system_dark: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ControlState {
    state: TaskState,
    has_task: bool,
}

impl ControlState {
    pub fn new(state: TaskState, has_task: bool) -> Self {
        Self { state, has_task }
    }

    pub fn can_start(&self) -> bool {
        self.has_task && self.state == TaskState::Queued
    }

    pub fn can_pause(&self) -> bool {
        self.has_task && self.state == TaskState::Running
    }

    pub fn can_resume(&self) -> bool {
        self.has_task && self.state == TaskState::Paused
    }

    pub fn can_stop(&self) -> bool {
        self.has_task
            && matches!(
                self.state,
                TaskState::Scanning | TaskState::Running | TaskState::Paused
            )
    }

    pub fn can_skip(&self) -> bool {
        self.has_task && matches!(self.state, TaskState::Running | TaskState::Paused)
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
    pub index: std::collections::HashMap<EntryId, usize>,
    pub files_done: u32,
    pub files_skipped: u32,
    pub files_failed: u32,
    pub totals: Totals,
    pub speed_history: std::collections::VecDeque<f64>,
    pub workers: Vec<WorkerProgress>,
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
            index: std::collections::HashMap::new(),
            files_done: 0,
            files_skipped: 0,
            files_failed: 0,
            totals: Totals::default(),
            speed_history: std::collections::VecDeque::with_capacity(120),
            workers: Vec::new(),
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
    pub dest_path: Option<PathBuf>,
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
            dest_path: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConflictView {
    pub task_id: TaskId,
    pub entry_id: EntryId,
    pub incoming: ConflictFile,
    pub existing: ConflictFile,
}

pub fn embed_source(relative: &str) -> Option<PathBuf> {
    let source = std::env::var_os("OMNICOPY_SOURCE_DIR").map(PathBuf::from)?;
    let candidate = source.join(relative);
    candidate.is_dir().then_some(candidate)
}

fn seed_environment(state: &mut AppState) {
    for (key, setter) in [("OMNICOPY_SEED_SOURCE", 0), ("OMNICOPY_SEED_TARGET", 1)] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if setter == 0 {
                state.source = Some(path);
            } else {
                state.target = Some(path);
            }
        }
    }
    if let Ok(task) = std::env::var("OMNICOPY_SEED_TASK") {
        state.selected = task.parse().ok();
        if let Some(id) = state.selected {
            state.task = Some(TaskView {
                id,
                ..TaskView::default()
            });
        }
    }
}

pub fn next_on_finish(current: OnFinish) -> OnFinish {
    match current {
        OnFinish::KeepOpen => OnFinish::CloseApp,
        OnFinish::CloseApp => OnFinish::Shutdown,
        OnFinish::Shutdown => OnFinish::Sleep,
        OnFinish::Sleep => OnFinish::Hibernate,
        OnFinish::Hibernate => OnFinish::KeepOpen,
    }
}

pub fn should_finish(state: &AppState) -> Option<OnFinish> {
    if state.preferences.on_finish == OnFinish::KeepOpen {
        return None;
    }
    if !state.queue_idle {
        return None;
    }
    if state.last_outcome != Some(TaskOutcome::Success) {
        return None;
    }
    Some(state.preferences.on_finish)
}

impl AppState {
    pub fn mode(&self) -> theme::Mode {
        theme::resolve_mode(self.preferences.ui_theme, self.system_dark)
    }

    pub fn prepare_test(&mut self) {
        self.test_mode = true;
        self.target = None;
    }

    pub fn prepare_copy(&mut self) {
        self.test_mode = false;
    }

    pub fn resolve_conflict(&mut self, _policy: ConflictPolicy, _apply_to_all: bool) {
        self.conflict = None;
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
                if let Some(summary) = self.tasks.iter_mut().find(|task| task.id == task_id) {
                    summary.state = state;
                }
                if (state.is_terminal() || state == TaskState::Stopping)
                    && self.conflict.as_ref().map(|conflict| conflict.task_id) == Some(task_id)
                {
                    self.conflict = None;
                }
            }
            EngineEvent::ScanProgress {
                task_id,
                files,
                bytes,
            } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.totals.files = files;
                    task.totals.bytes = bytes;
                }
            }
            EngineEvent::EntriesLoaded { task_id, entries } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.files = entries.into_iter().map(FileRow::from).collect();
                    task.index = task
                        .files
                        .iter()
                        .enumerate()
                        .map(|(index, row)| (row.id, index))
                        .collect();
                }
                self.file_scroll_y = 0.0;
            }
            EngineEvent::EntryUpdated { task_id, entry } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    let row = FileRow::from(entry);
                    let follow = row.status == EntryStatus::Writing;
                    let row_id = row.id;
                    if let Some(&index) = task.index.get(&row_id) {
                        task.files[index] = row;
                    } else {
                        task.index.insert(row_id, task.files.len());
                        task.files.push(row);
                    }
                    if follow {
                        self.follow_entry = Some(row_id);
                    }
                }
            }
            EngineEvent::EntryDestRenamed {
                task_id,
                entry_id,
                dest_path,
            } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                    && let Some(&index) = task.index.get(&entry_id)
                {
                    task.files[index].dest_path = Some(dest_path);
                }
            }
            EngineEvent::Progress {
                task_id,
                bytes_done,
                bytes_total,
                files_done,
                files_skipped,
                files_failed,
                speed_bps,
                eta_secs,
                workers,
            } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.workers = workers;
                    task.bytes_done = bytes_done;
                    task.bytes_total = bytes_total;
                    task.files_done = files_done;
                    task.files_skipped = files_skipped;
                    task.files_failed = files_failed;
                    task.speed_bps = speed_bps;
                    task.eta_secs = eta_secs;
                    if task.speed_history.len() >= 120 {
                        task.speed_history.pop_front();
                    }
                    task.speed_history.push_back(speed_bps);
                    task.progress = if bytes_total > 0 {
                        (bytes_done as f32 / bytes_total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                }
            }
            EngineEvent::TaskList { tasks } => {
                self.tasks = tasks;
                if let Some(selected) = self.selected
                    && !self.tasks.iter().any(|task| task.id == selected)
                {
                    self.selected = None;
                    self.task = None;
                }
            }
            EngineEvent::TaskSelected { task_id } => {
                self.selected = Some(task_id);
                if self.task.as_ref().map(|task| task.id) != Some(task_id) {
                    self.task = Some(TaskView {
                        id: task_id,
                        ..TaskView::default()
                    });
                }
                if let Some(summary) = self.tasks.iter().find(|task| task.id == task_id)
                    && let Some(task) = self.task.as_mut()
                {
                    task.totals = summary.totals;
                }
            }
            EngineEvent::Targets { favorites, recents } => {
                self.favorites = favorites;
                self.recents = recents;
            }
            EngineEvent::QueueIdle { idle } => {
                self.queue_idle = idle;
            }
            EngineEvent::PreferencesChanged { preferences } => {
                self.verify_after_copy = preferences.verify_after_copy;
                self.preferences = preferences.clone();
                self.preferences_draft = preferences;
            }
            EngineEvent::ConflictRequested {
                task_id,
                entry_id,
                incoming,
                existing,
            } => {
                self.conflict = Some(ConflictView {
                    task_id,
                    entry_id,
                    incoming,
                    existing,
                });
            }
            EngineEvent::LogLine { line, .. } => {
                self.error = Some(line);
            }
            EngineEvent::TaskFinished { task_id, outcome } => {
                let new_state = match outcome {
                    TaskOutcome::Success | TaskOutcome::CompletedWithErrors => TaskState::Done,
                    TaskOutcome::Cancelled => TaskState::Cancelled,
                    TaskOutcome::Failed => TaskState::Failed,
                };
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
                    task.state = new_state;
                    task.busy = false;
                    if outcome == TaskOutcome::CompletedWithErrors && self.error.is_none() {
                        self.error = Some("Completed with errors".to_string());
                    }
                }
                self.last_outcome = Some(outcome);
                if let Some(summary) = self.tasks.iter_mut().find(|task| task.id == task_id) {
                    summary.state = new_state;
                }
                if self.conflict.as_ref().map(|conflict| conflict.task_id) == Some(task_id) {
                    self.conflict = None;
                }
                if self.selected == Some(task_id)
                    && self.tasks.iter().any(|task| task.id != task_id)
                {
                    self.selected = None;
                    self.task = None;
                }
            }
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new().0
    }
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let boot_task = iced::system::theme().map(Message::SystemThemeChanged);
        let app = match open_engine() {
            Ok((engine, instance)) => {
                let _ = engine.recover();
                let _ = engine.load_preferences();
                let _ = engine.load_targets();
                Self {
                    engine: Some(engine),
                    _instance: Some(instance),
                    state: initial_state(),
                    fatal: None,
                    finish_acted: false,
                }
            }
            Err(error) => Self {
                engine: None,
                _instance: None,
                state: initial_state(),
                fatal: Some(error),
                finish_acted: false,
            },
        };
        (app, boot_task)
    }

    pub fn update(state: &mut Self, message: Message) -> Task<Message> {
        if message_is_poll(&message)
            && !state.finish_acted
            && let Some(action) = should_finish(&state.state)
        {
            state.finish_acted = true;
            if let Err(error) = crate::power::run(action) {
                state.state.error = Some(error);
                state.finish_acted = false;
                return Task::none();
            }
            return iced::exit();
        }
        match message {
            Message::Poll => {
                if let Some(engine) = &state.engine {
                    for event in engine.drain_events(10_000) {
                        state.state.apply_event(event);
                    }
                    if state.state.selected.is_none() && !state.state.tasks.is_empty() {
                        let id = state
                            .state
                            .tasks
                            .iter()
                            .find(|task| {
                                matches!(task.state, TaskState::Scanning | TaskState::Running)
                            })
                            .or_else(|| state.state.tasks.first())
                            .map(|task| task.id)
                            .unwrap();
                        state.state.selected = Some(id);
                        let _ = engine.load_task(id);
                    }
                }
                if let Some(entry_id) = state.state.follow_entry.take()
                    && state.state.auto_scroll
                    && let Some(task) = &state.state.task
                    && let Some(&index) = task.index.get(&entry_id)
                {
                    let row_top = index as f32 * ROW_HEIGHT;
                    let viewport = state.state.viewport_h.max(ROW_HEIGHT);
                    let top = state.state.file_scroll_y;
                    let bottom = top + viewport - ROW_HEIGHT;
                    if row_top < top || row_top > bottom {
                        let max_scroll = (task.files.len() as f32 * ROW_HEIGHT - viewport).max(0.0);
                        let y = (row_top - (viewport - ROW_HEIGHT) / 2.0).clamp(0.0, max_scroll);
                        state.state.expected_scroll = Some(y);
                        state.state.file_scroll_y = y;
                        return iced::widget::operation::scroll_to(
                            FILE_LIST_SCROLL_ID,
                            iced::widget::operation::AbsoluteOffset {
                                x: None,
                                y: Some(y),
                            },
                        );
                    }
                }
            }
            Message::Start => {
                state.state.prepare_copy();
                create_task_from_selection(state);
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
                state.state.conflict = None;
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
                state.state.preferences_draft.verify_after_copy =
                    !state.state.preferences_draft.verify_after_copy;
                state.state.verify_after_copy = state.state.preferences_draft.verify_after_copy;
            }
            Message::CycleThreads => {
                state.state.preferences_draft.threads =
                    next_threads(state.state.preferences_draft.threads);
            }
            Message::CycleHash => {
                state.state.preferences_draft.algorithm =
                    next_hash(state.state.preferences_draft.algorithm);
            }
            Message::CycleHistory => {
                state.state.preferences_draft.history_days =
                    next_history(state.state.preferences_draft.history_days);
            }
            Message::UseTarget(path) => {
                state.state.target = Some(path);
            }
            Message::AddFavorite(path) => {
                state.state.favorites.push(path.clone());
                if let Some(engine) = &state.engine {
                    let _ = engine.add_favorite(path);
                }
                state.state.target = None;
            }
            Message::RemoveFavorite(path) => {
                if let Some(engine) = &state.engine {
                    let _ = engine.remove_favorite(path);
                }
            }
            Message::CycleOnFinish => {
                state.state.preferences_draft.on_finish = match state.state.preferences.on_finish {
                    OnFinish::KeepOpen => OnFinish::CloseApp,
                    OnFinish::CloseApp => OnFinish::Shutdown,
                    OnFinish::Shutdown => OnFinish::Sleep,
                    OnFinish::Sleep => OnFinish::Hibernate,
                    OnFinish::Hibernate => OnFinish::KeepOpen,
                };
                state.state.preferences.on_finish = state.state.preferences_draft.on_finish;
                if let Some(engine) = &state.engine {
                    let _ = engine.set_preferences(state.state.preferences.clone());
                }
            }
            Message::CycleConflict => {
                state.state.preferences_draft.collision_policy =
                    next_conflict_policy(state.state.preferences_draft.collision_policy);
            }
            Message::ResolveConflict {
                policy,
                apply_to_all,
            } => {
                if let Some(conflict) = &state.state.conflict
                    && let Some(engine) = &state.engine
                {
                    let _ = engine.resolve_conflict(
                        conflict.task_id,
                        conflict.entry_id,
                        policy,
                        apply_to_all,
                    );
                }
                state.state.conflict = None;
            }
            Message::RetryFailed => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.retry_failed(task.id);
                }
            }
            Message::ExportReport => {
                if let Some(task) = &state.state.task
                    && task.state.is_terminal()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("omnicopy-report.html")
                        .save_file()
                    && let Some(engine) = &state.engine
                {
                    let format = report_format_for(&path);
                    let _ = engine.export_report(task.id, path, format, false);
                }
            }
            Message::TestSources => {
                state.state.prepare_test();
                if let (Some(engine), Some(source)) = (&state.engine, state.state.source.clone()) {
                    match engine.test(vec![source]) {
                        Ok(_) => {
                            state.state.selected = None;
                            state.state.task = None;
                            state.state.error = None;
                        }
                        Err(error) => state.state.error = Some(error.to_string()),
                    }
                } else {
                    state.state.error = Some("Pick a source first.".to_string());
                }
            }
            Message::VerifyTask => {
                if let (Some(engine), Some(task)) = (&state.engine, &state.state.task) {
                    let _ = engine.verify(task.id);
                }
            }
            Message::SaveChecksums => {
                if let Some(task) = &state.state.task
                    && task.state.is_terminal()
                    && let Some(engine) = &state.engine
                {
                    let algorithm = state.state.preferences_draft.algorithm;
                    let extension = extension_for(algorithm);
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("checksums.{extension}"))
                        .save_file()
                    {
                        let _ = engine.save_checksums(task.id, path, algorithm, false);
                    }
                }
            }
            Message::VerifyFromClipboard => {
                if let Some(task) = &state.state.task
                    && task.state.is_terminal()
                {
                    let task_id = task.id;
                    return Task::perform(read_clipboard(), move |text| Message::ClipboardRead {
                        task_id,
                        text,
                    });
                }
            }
            Message::ClipboardRead { task_id, text } => {
                if let Some(engine) = &state.engine
                    && let Some((algorithm, _entries)) = parse_from_clipboard(&text)
                {
                    let file = std::env::temp_dir().join("omnicopy-clipboard.checksum");
                    if std::fs::write(&file, text).is_ok() {
                        let _ = engine.verify_checksum_file_with_algorithm(
                            task_id,
                            file,
                            Some(algorithm),
                        );
                    }
                }
            }
            Message::SavePreferences => {
                state.state.preferences = state.state.preferences_draft.clone();
                if let Some(engine) = &state.engine {
                    let _ = engine.set_preferences(state.state.preferences.clone());
                }
            }
            Message::ToggleOperation => {
                state.state.operation = if state.state.operation == TaskKind::Move {
                    TaskKind::Copy
                } else {
                    TaskKind::Move
                };
            }
            Message::ColumnResizeStart(column) => {
                state.state.resizing_column = Some(column);
                state.state.resize_last_x = None;
            }
            Message::ColumnResizeMove(x) => {
                if let Some(column) = state.state.resizing_column {
                    if let Some(last) = state.state.resize_last_x {
                        state.state.column_widths.apply_drag(column, x - last);
                    }
                    state.state.resize_last_x = Some(x);
                }
            }
            Message::ColumnResizeEnd => {
                state.state.resizing_column = None;
                state.state.resize_last_x = None;
            }
            Message::ResetColumnWidths => {
                state.state.column_widths = ColumnWidths::default();
            }
            Message::ToggleAutoScroll => {
                state.state.auto_scroll = !state.state.auto_scroll;
                if state.state.auto_scroll
                    && let Some(task) = &state.state.task
                {
                    state.state.follow_entry = task
                        .files
                        .iter()
                        .find(|file| file.status == EntryStatus::Writing)
                        .map(|file| file.id)
                        .or(state.state.selected_entry);
                }
            }
            Message::FilesScrolled { offset, viewport_h } => {
                let offset = offset.max(0.0);
                let programmatic = state
                    .state
                    .expected_scroll
                    .take()
                    .is_some_and(|expected| (offset - expected).abs() <= 24.0);
                if !programmatic
                    && state.state.auto_scroll
                    && (offset - state.state.file_scroll_y).abs() > 2.0
                {
                    state.state.auto_scroll = false;
                }
                state.state.file_scroll_y = offset;
                state.state.viewport_h = viewport_h.max(1.0);
            }
            Message::Tab(tab) => {
                state.state.tab = tab;
            }
            Message::SelectTask(id) => {
                state.state.selected = Some(id);
                if let Some(engine) = &state.engine {
                    let _ = engine.load_task(id);
                }
            }
            Message::DeleteTask(id) => {
                if let Some(engine) = &state.engine {
                    let _ = engine.delete_task(id);
                }
            }
            Message::CancelTask(id) => {
                state.state.conflict = None;
                if let Some(engine) = &state.engine {
                    let _ = engine.cancel_task(id);
                }
            }
            Message::ClearHistory => {
                if let Some(engine) = &state.engine {
                    let _ = engine.clear_history();
                }
            }
            Message::PickSource => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    state.state.source = Some(path);
                }
            }
            Message::PickTarget => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    state.state.target = Some(path);
                }
            }
            Message::RowSelected(entry_id) => {
                state.state.selected_entry = Some(entry_id);
            }
            Message::SystemThemeChanged(mode) => match mode {
                iced::theme::Mode::Light => state.state.system_dark = false,
                iced::theme::Mode::Dark => state.state.system_dark = true,
                iced::theme::Mode::None => {}
            },
            Message::ToggleTheme => {
                let next = match state.state.mode() {
                    theme::Mode::Light => UiTheme::Dark,
                    theme::Mode::Dark => UiTheme::Light,
                };
                state.state.preferences.ui_theme = next;
                state.state.preferences_draft.ui_theme = next;
                if let Some(engine) = &state.engine {
                    let _ = engine.set_preferences(state.state.preferences.clone());
                }
            }
        }
        Task::none()
    }

    pub fn view(state: &Self) -> Element<'_, Message> {
        let palette = theme::palette(state.state.mode());
        if let Some(fatal) = &state.fatal {
            return container(
                container(
                    column![
                        text("OmniCopy cannot start")
                            .size(16)
                            .font(theme::semibold())
                            .color(palette.text),
                        text(fatal.clone()).size(12).color(palette.muted),
                    ]
                    .spacing(6),
                )
                .padding(24)
                .style(theme::card(palette)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(theme::app_background(palette))
            .into();
        }

        let content: Element<'_, Message> = match state.state.tab {
            Tab::FileList => column![
                operation_panel(&state.state, palette),
                container(crate::views::file_list::view(&state.state))
                    .padding(16)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(theme::card(palette)),
            ]
            .spacing(12)
            .height(Length::Fill)
            .into(),
            Tab::Options => options_view(&state.state, palette),
            Tab::Target => crate::views::target_tab::view(&state.state),
            Tab::Status => status_view(&state.state, palette),
            Tab::Log => log_view(&state.state, palette),
            Tab::About => about_view(palette),
        };
        let main = column![tabs(state.state.tab, palette), content]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(12);

        let mut root = column![top_bar(&state.state, palette)].spacing(0);
        if let Some(error) = &state.state.error {
            root = root.push(
                container(text(error.clone()).size(12).color(palette.text))
                    .padding([8, 16])
                    .width(Length::Fill)
                    .style(theme::alert(palette, palette.danger)),
            );
        }
        if let Some(conflict) = &state.state.conflict {
            root = root.push(conflict_view(conflict, palette));
        }
        root = root.push(row![sidebar_view(&state.state, palette), main].height(Length::Fill));
        container(root)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::app_background(palette))
            .into()
    }

    pub fn subscription(state: &Self) -> Subscription<Message> {
        let mut subscriptions = vec![
            iced::time::every(Duration::from_millis(100)).map(|_| Message::Poll),
            iced::system::theme_changes().map(Message::SystemThemeChanged),
        ];
        if state.state.resizing_column.is_some() {
            subscriptions.push(iced::event::listen_with(resize_event));
        }
        Subscription::batch(subscriptions)
    }

    pub fn theme(state: &Self) -> Theme {
        theme::iced_theme(state.state.mode())
    }
}

fn initial_state() -> AppState {
    let mut state = AppState::default();
    if let Some(source) = embed_source("src") {
        state.source = Some(source);
    }
    if let Some(target) = embed_source("dst") {
        state.target = Some(target);
    }
    seed_environment(&mut state);
    if let Ok(tab) = std::env::var("OMNICOPY_START_TAB") {
        state.tab = match tab.as_str() {
            "target" => Tab::Target,
            "options" => Tab::Options,
            "status" => Tab::Status,
            "log" => Tab::Log,
            "about" => Tab::About,
            _ => Tab::FileList,
        };
    }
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
                dest_path: None,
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

fn message_is_poll(message: &Message) -> bool {
    matches!(message, Message::Poll)
}

fn resize_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::ColumnResizeMove(position.x))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(Message::ColumnResizeEnd)
        }
        _ => None,
    }
}

async fn read_clipboard() -> String {
    String::new()
}

fn create_task_from_selection(app: &mut App) -> bool {
    let Some(engine) = app.engine.as_ref() else {
        return false;
    };
    let (Some(source), Some(target)) = (app.state.source.clone(), app.state.target.clone()) else {
        app.state.error = Some("Pick a source and a target first.".to_string());
        return false;
    };
    let task = NewTask {
        kind: app.state.operation,
        sources: vec![source],
        targets: vec![target],
        options: app.state.preferences_draft.copy_options(),
        path_mode: PathMode::AppendName,
    };
    match engine.create_task(task) {
        Ok(_) => {
            app.state.selected = None;
            app.state.task = None;
            app.state.error = None;
            true
        }
        Err(error) => {
            app.state.error = Some(error.to_string());
            false
        }
    }
}

fn open_engine() -> Result<(EngineHandle, InstanceLock), String> {
    let dirs = directories::ProjectDirs::from("dev", "OmniCopy", "OmniCopy")
        .ok_or_else(|| "no data directory available".to_string())?;
    std::fs::create_dir_all(dirs.data_dir()).map_err(|error| error.to_string())?;
    let instance = InstanceLock::acquire(&dirs.data_dir().join("omnicopy.lock")).map_err(
        |error| match error {
            LockError::AlreadyRunning => "OmniCopy is already running.".to_string(),
            LockError::Io(error) => error.to_string(),
        },
    )?;
    let store =
        Store::open(&dirs.data_dir().join("omnicopy.db")).map_err(|error| error.to_string())?;
    let engine = spawn(store, Arc::new(SystemPlatform)).map_err(|error| error.to_string())?;
    Ok((engine, instance))
}

fn top_bar(state: &AppState, p: theme::Palette) -> Element<'_, Message> {
    let theme_label = match state.mode() {
        theme::Mode::Light => "☀ Light",
        theme::Mode::Dark => "☾ Dark",
    };
    let on_finish = match state.preferences_draft.on_finish {
        OnFinish::KeepOpen => "Keep open",
        OnFinish::CloseApp => "Close app",
        OnFinish::Shutdown => "Shutdown",
        OnFinish::Sleep => "Sleep",
        OnFinish::Hibernate => "Hibernate",
    };
    let start_label = if state.operation == TaskKind::Move {
        "Start move"
    } else {
        "Start copy"
    };
    let brand = row![
        container(text("◆").size(15).color(p.accent)).padding([4, 7]),
        text("OmniCopy")
            .size(18)
            .font(theme::semibold())
            .color(p.text),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let operation = container(
        row![
            button(text("Copy").size(12))
                .style(theme::button_tab(p, state.operation != TaskKind::Move))
                .on_press_maybe(
                    (state.operation != TaskKind::Copy).then_some(Message::ToggleOperation)
                ),
            button(text("Move").size(12))
                .style(theme::button_tab(p, state.operation == TaskKind::Move))
                .on_press_maybe(
                    (state.operation != TaskKind::Move).then_some(Message::ToggleOperation)
                ),
        ]
        .spacing(2),
    )
    .padding(3)
    .style(theme::card_alt(p));
    let actions = row![
        button(text(theme_label).size(12))
            .style(theme::button_secondary(p))
            .on_press(Message::ToggleTheme),
        button(text(format!("On finish: {on_finish}")).size(12))
            .style(theme::button_ghost(p))
            .on_press(Message::CycleOnFinish),
        button(
            text(if state.preferences_draft.verify_after_copy {
                "Verify: on"
            } else {
                "Verify: off"
            })
            .size(12)
        )
        .style(theme::button_ghost(p))
        .on_press(Message::ToggleVerify),
        button(text(start_label).size(13).font(theme::semibold()))
            .style(theme::button_primary(p))
            .on_press(Message::Start),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    container(
        row![brand, operation, space().width(Length::Fill), actions]
            .spacing(16)
            .align_y(Alignment::Center),
    )
    .padding([10, 16])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(p.surface)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .into()
}

fn short_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = value.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn path_picker(
    label: &'static str,
    value: &str,
    message: Message,
    p: theme::Palette,
) -> Element<'static, Message> {
    container(
        column![
            text(label).size(10).font(theme::semibold()).color(p.muted),
            row![
                text(short_text(value, 30)).size(11).color(p.text),
                space().width(Length::Fill),
                button(text("Change").size(11))
                    .style(theme::button_ghost(p))
                    .on_press(message),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(2),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::card_alt(p))
    .into()
}

fn sidebar_view(state: &AppState, p: theme::Palette) -> Element<'_, Message> {
    let source = state
        .source
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "Not selected".to_string());
    let target = state
        .target
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "Not selected".to_string());
    let start_label = if state.operation == TaskKind::Move {
        "Start move"
    } else {
        "Start copy"
    };
    let new_transfer = container(
        column![
            text("New transfer")
                .size(13)
                .font(theme::semibold())
                .color(p.text),
            path_picker("SOURCE", &source, Message::PickSource, p),
            path_picker("TARGET", &target, Message::PickTarget, p),
            button(text(start_label).font(theme::semibold()))
                .style(theme::button_primary(p))
                .on_press(Message::Start)
                .width(Length::Fill),
            row![
                checkbox(state.preferences_draft.verify_after_copy)
                    .on_toggle(|_| Message::ToggleVerify)
                    .style(theme::checkbox(p)),
                text("Verify after copy").size(11).color(p.muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    )
    .padding(14)
    .width(Length::Fill)
    .style(theme::card(p));

    let mut tasks = column![
        row![
            text("Tasks").size(13).font(theme::semibold()).color(p.text),
            space().width(Length::Fill),
            text(state.tasks.len().to_string()).size(11).color(p.muted),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(6);
    for task in &state.tasks {
        let selected = state.selected == Some(task.id);
        let label = format!("{}  #{}", state_label(task.state), task.id);
        let mut entry = button(text(label).size(11))
            .style(theme::button_tab(p, selected))
            .width(Length::Fill);
        if !selected {
            entry = entry.on_press(Message::SelectTask(task.id));
        }
        tasks = tasks.push(entry);
    }
    if state.tasks.is_empty() {
        tasks = tasks.push(text("No tasks yet").size(11).color(p.muted));
    }
    if let Some(selected) = state.selected {
        let selected_state = state
            .tasks
            .iter()
            .find(|task| task.id == selected)
            .map(|task| task.state);
        match selected_state {
            Some(selected_state) if selected_state.is_terminal() => {
                for (label, message) in [
                    ("Delete selected", Message::DeleteTask(selected)),
                    ("Retry failed", Message::RetryFailed),
                    ("Export report", Message::ExportReport),
                    ("Save checksums", Message::SaveChecksums),
                    ("Verify from clipboard", Message::VerifyFromClipboard),
                ] {
                    tasks = tasks.push(
                        button(text(label).size(11))
                            .style(theme::button_secondary(p))
                            .on_press(message)
                            .width(Length::Fill),
                    );
                }
            }
            Some(_) => {
                tasks = tasks.push(
                    button(text("Cancel selected").size(11))
                        .style(theme::button_secondary(p))
                        .on_press(Message::CancelTask(selected))
                        .width(Length::Fill),
                );
            }
            None => {}
        }
    }
    tasks = tasks.push(
        button(text("Clear history").size(11))
            .style(theme::button_ghost(p))
            .on_press(Message::ClearHistory)
            .width(Length::Fill),
    );
    let tasks_card = container(scrollable(tasks).style(theme::scrollable(p)))
        .padding(14)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card(p));

    container(
        column![new_transfer, tasks_card]
            .spacing(12)
            .height(Length::Fill),
    )
    .width(272)
    .padding(12)
    .into()
}

fn tabs(active: Tab, p: theme::Palette) -> Element<'static, Message> {
    let mut bar = row![].spacing(4).align_y(Alignment::Center);
    for (tab, label) in [
        (Tab::FileList, "File list"),
        (Tab::Target, "Target"),
        (Tab::Options, "Options"),
        (Tab::Status, "Status"),
        (Tab::Log, "Log"),
        (Tab::About, "About"),
    ] {
        bar = bar.push(
            button(text(label).size(12))
                .style(theme::button_tab(p, tab == active))
                .on_press(Message::Tab(tab)),
        );
    }
    bar.into()
}

fn operation_panel(state: &AppState, p: theme::Palette) -> Element<'_, Message> {
    let Some(task) = &state.task else {
        return container(
            column![
                text("Ready to copy")
                    .size(15)
                    .font(theme::semibold())
                    .color(p.text),
                text("Choose a source and a target in the sidebar, then press Start.")
                    .size(12)
                    .color(p.muted),
            ]
            .spacing(4),
        )
        .padding(18)
        .width(Length::Fill)
        .style(theme::card(p))
        .into();
    };
    let control = ControlState::new(task.state, true);
    let label = if task.state == TaskState::Done && task.files_failed > 0 {
        "Done with errors"
    } else {
        state_label(task.state)
    };
    let source = state
        .source
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "No source".to_string());
    let target = state
        .target
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "No target".to_string());

    let mut panel = column![
        row![
            text(label).size(15).font(theme::semibold()).color(p.text),
            space().width(Length::Fill),
            text(format!("{:.1}%", task.progress * 100.0))
                .size(13)
                .font(theme::semibold())
                .color(p.accent),
        ]
        .align_y(Alignment::Center),
        text(format!(
            "{}  →  {}",
            short_text(&source, 44),
            short_text(&target, 44)
        ))
        .size(11)
        .color(p.muted),
        progress_bar(0.0..=1.0, task.progress)
            .girth(8)
            .style(theme::progress(p)),
    ]
    .spacing(8);

    if matches!(
        task.state,
        TaskState::Running | TaskState::Paused | TaskState::Stopping | TaskState::Verifying
    ) {
        let slot_count = if task.workers.is_empty() {
            state.preferences_draft.threads.max(1)
        } else {
            task.workers.len()
        };
        let mut workers = column![].spacing(6);
        for index in 0..slot_count {
            let worker = task.workers.iter().find(|worker| worker.worker == index);
            let active =
                worker.and_then(|worker| worker.entry_id.map(|entry_id| (worker, entry_id)));
            let (name, done, total, worker_speed, fraction) = match active {
                Some((worker, entry_id)) => {
                    let name = task
                        .index
                        .get(&entry_id)
                        .map(|&row| task.files[row].path.display().to_string())
                        .unwrap_or_else(|| format!("File #{entry_id}"));
                    let fraction = if worker.bytes_total > 0 {
                        (worker.bytes_done as f32 / worker.bytes_total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (
                        name,
                        worker.bytes_done,
                        worker.bytes_total,
                        worker.speed_bps,
                        fraction,
                    )
                }
                None => ("Waiting for a file".to_string(), 0, 0, 0.0, 0.0),
            };
            workers = workers.push(
                row![
                    container(
                        text(format!("{}", index + 1))
                            .size(10)
                            .font(theme::semibold())
                            .color(p.accent)
                    )
                    .padding([2, 6])
                    .style(theme::pill(p)),
                    text(short_text(&name, 60))
                        .size(11)
                        .color(p.text)
                        .width(Length::Fill)
                        .wrapping(iced::widget::text::Wrapping::None),
                    text(format!("{} / {}", format_bytes(done), format_bytes(total)))
                        .size(11)
                        .color(p.muted),
                    text(format_speed(worker_speed)).size(11).color(p.muted),
                    text(format!("{:.0}%", fraction * 100.0))
                        .size(11)
                        .color(p.text),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            workers = workers.push(
                progress_bar(0.0..=1.0, fraction)
                    .girth(6)
                    .style(theme::progress(p)),
            );
        }
        panel = panel.push(
            container(workers)
                .padding(10)
                .width(Length::Fill)
                .style(theme::card_alt(p)),
        );
    }

    let mut stats = row![
        text(format!(
            "{} / {}",
            format_bytes(task.bytes_done),
            format_bytes(task.bytes_total)
        ))
        .size(11)
        .color(p.text),
        text(format!(
            "{} done / {} files",
            task.files_done, task.totals.files
        ))
        .size(11)
        .color(p.muted),
        text(format_speed(task.speed_bps)).size(11).color(p.muted),
        text(format_eta(task.eta_secs)).size(11).color(p.muted),
    ]
    .spacing(14)
    .align_y(Alignment::Center);
    if task.files_failed > 0 {
        stats = stats.push(
            text(format!("{} failed", task.files_failed))
                .size(11)
                .color(p.danger),
        );
    }
    if task.files_skipped > 0 {
        stats = stats.push(
            text(format!("{} skipped", task.files_skipped))
                .size(11)
                .color(p.warning),
        );
    }
    panel = panel.push(stats);
    panel = panel.push(
        row![
            button(text("Pause").size(12))
                .style(theme::button_secondary(p))
                .on_press_maybe(control.can_pause().then_some(Message::Pause)),
            button(text("Resume").size(12))
                .style(theme::button_secondary(p))
                .on_press_maybe(control.can_resume().then_some(Message::Resume)),
            button(text("Skip").size(12))
                .style(theme::button_ghost(p))
                .on_press_maybe(control.can_skip().then_some(Message::Skip)),
            button(text("Stop").size(12))
                .style(theme::button_danger(p))
                .on_press_maybe(control.can_stop().then_some(Message::Stop)),
            space().width(Length::Fill),
            row![
                checkbox(state.preferences_draft.verify_after_copy)
                    .on_toggle(|_| Message::ToggleVerify)
                    .style(theme::checkbox(p)),
                text("Verify").size(11).color(p.muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                checkbox(false).style(theme::checkbox(p)),
                text("Unattended").size(11).color(p.muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    container(panel.spacing(10))
        .padding(16)
        .width(Length::Fill)
        .style(theme::card(p))
        .into()
}

fn next_conflict_policy(current: ConflictPolicy) -> ConflictPolicy {
    match current {
        ConflictPolicy::Ask => ConflictPolicy::Skip,
        ConflictPolicy::Skip => ConflictPolicy::Overwrite,
        ConflictPolicy::Overwrite => ConflictPolicy::KeepBoth,
        _ => ConflictPolicy::Ask,
    }
}

fn conflict_label(policy: ConflictPolicy) -> &'static str {
    match policy {
        ConflictPolicy::Ask => "Ask",
        ConflictPolicy::Overwrite => "Overwrite",
        ConflictPolicy::Skip => "Skip",
        ConflictPolicy::KeepBoth => "Keep both",
        _ => "Advanced",
    }
}

fn report_format_for(path: &std::path::Path) -> ReportFormat {
    match path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("csv") => ReportFormat::Csv,
        Some("txt") => ReportFormat::Txt,
        _ => ReportFormat::Html,
    }
}

fn resolve_button(
    label: &'static str,
    policy: ConflictPolicy,
    apply_to_all: bool,
    p: theme::Palette,
) -> Element<'static, Message> {
    button(text(label).size(11))
        .style(theme::button_secondary(p))
        .on_press(Message::ResolveConflict {
            policy,
            apply_to_all,
        })
        .into()
}

fn conflict_view(conflict: &ConflictView, p: theme::Palette) -> Element<'_, Message> {
    container(
        column![
            text("Destination file already exists")
                .size(14)
                .font(theme::semibold())
                .color(p.warning),
            row![
                text("Incoming").width(80).size(11).color(p.muted),
                text(conflict.incoming.path.display().to_string())
                    .width(Length::Fill)
                    .size(11)
                    .color(p.text),
                text(format_bytes(conflict.incoming.size))
                    .size(11)
                    .color(p.muted),
            ]
            .spacing(8),
            row![
                text("Existing").width(80).size(11).color(p.muted),
                text(conflict.existing.path.display().to_string())
                    .width(Length::Fill)
                    .size(11)
                    .color(p.text),
                text(format_bytes(conflict.existing.size))
                    .size(11)
                    .color(p.muted),
            ]
            .spacing(8),
            row![
                resolve_button("Overwrite", ConflictPolicy::Overwrite, false, p),
                resolve_button("Overwrite all", ConflictPolicy::Overwrite, true, p),
                resolve_button("Skip", ConflictPolicy::Skip, false, p),
                resolve_button("Skip all", ConflictPolicy::Skip, true, p),
                resolve_button("Keep both", ConflictPolicy::KeepBoth, false, p),
            ]
            .spacing(6),
            row![
                resolve_button("Overwrite older", ConflictPolicy::OverwriteOlder, true, p),
                resolve_button("Replace smaller", ConflictPolicy::OverwriteSmaller, true, p),
                resolve_button(
                    "Replace if size differs",
                    ConflictPolicy::OverwriteDifferentSize,
                    true,
                    p
                ),
            ]
            .spacing(6),
            row![
                resolve_button("Rename incoming", ConflictPolicy::RenameIncoming, true, p),
                resolve_button("Rename target", ConflictPolicy::RenameTarget, true, p),
                resolve_button(
                    "Rename older target",
                    ConflictPolicy::RenameTargetOlder,
                    true,
                    p
                ),
                resolve_button(
                    "Rename different time",
                    ConflictPolicy::RenameTargetDifferentTime,
                    true,
                    p
                ),
            ]
            .spacing(6),
        ]
        .spacing(8),
    )
    .padding(14)
    .width(Length::Fill)
    .style(theme::alert(p, p.danger))
    .into()
}

fn options_view(state: &AppState, p: theme::Palette) -> Element<'_, Message> {
    let draft = &state.preferences_draft;
    container(
        column![
            text("Preferences")
                .size(16)
                .font(theme::semibold())
                .color(p.text),
            row![
                checkbox(draft.verify_after_copy)
                    .on_toggle(|_| Message::ToggleVerify)
                    .style(theme::checkbox(p)),
                text("Verify after copy").size(12).color(p.text),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                button(text(format!("Threads: {}", draft.threads)).size(12))
                    .style(theme::button_secondary(p))
                    .on_press(Message::CycleThreads),
                button(text(format!("Hash: {}", hash_label(draft.algorithm))).size(12))
                    .style(theme::button_secondary(p))
                    .on_press(Message::CycleHash),
                button(text(format!("History: {}", history_label(draft.history_days))).size(12))
                    .style(theme::button_secondary(p))
                    .on_press(Message::CycleHistory),
                button(
                    text(format!(
                        "Collision: {}",
                        conflict_label(draft.collision_policy)
                    ))
                    .size(12)
                )
                .style(theme::button_secondary(p))
                .on_press(Message::CycleConflict),
            ]
            .spacing(8),
            button(text("Save preferences").size(12).font(theme::semibold()))
                .style(theme::button_primary(p))
                .on_press(Message::SavePreferences),
            text("These defaults apply to new tasks; a running task keeps its options.")
                .size(11)
                .color(p.muted),
        ]
        .spacing(12),
    )
    .padding(20)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::card(p))
    .into()
}

fn next_threads(current: usize) -> usize {
    match current {
        1 => 2,
        2 => 4,
        4 => 8,
        _ => 1,
    }
}

fn next_hash(current: HashAlgorithm) -> HashAlgorithm {
    match current {
        HashAlgorithm::Crc32 => HashAlgorithm::Md5,
        HashAlgorithm::Md5 => HashAlgorithm::Sha1,
        HashAlgorithm::Sha1 => HashAlgorithm::Sha256,
        HashAlgorithm::Sha256 => HashAlgorithm::Blake3,
        HashAlgorithm::Blake3 => HashAlgorithm::Crc32,
    }
}

fn next_history(current: u32) -> u32 {
    match current {
        0 => 1,
        1 => 7,
        _ => 0,
    }
}

fn hash_label(algorithm: HashAlgorithm) -> &'static str {
    match algorithm {
        HashAlgorithm::Crc32 => "CRC32",
        HashAlgorithm::Md5 => "MD5",
        HashAlgorithm::Sha1 => "SHA1",
        HashAlgorithm::Sha256 => "SHA256",
        HashAlgorithm::Blake3 => "BLAKE3",
    }
}

fn history_label(days: u32) -> String {
    match days {
        0 => "Forever".to_string(),
        1 => "1 day".to_string(),
        7 => "1 week".to_string(),
        other => format!("{other} days"),
    }
}

fn about_view(p: theme::Palette) -> Element<'static, Message> {
    let mut content = column![
        text("About OmniCopy")
            .size(16)
            .font(theme::semibold())
            .color(p.text)
    ]
    .spacing(8);
    for (label, value) in crate::views::about::about_lines() {
        content = content.push(
            row![
                text(label)
                    .width(90)
                    .size(11)
                    .font(theme::semibold())
                    .color(p.muted),
                text(value).size(12).color(p.text),
            ]
            .spacing(8),
        );
    }
    container(content)
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card(p))
        .into()
}

fn status_view(state: &AppState, p: theme::Palette) -> Element<'_, Message> {
    let Some(task) = &state.task else {
        return container(text("No task selected").size(12).color(p.muted))
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::card(p))
            .into();
    };
    let mut content = column![
        text("Status")
            .size(16)
            .font(theme::semibold())
            .color(p.text)
    ]
    .spacing(8);
    for (label, value) in crate::views::status_tab::status_lines(task) {
        content = content.push(
            container(
                row![
                    text(label)
                        .width(120)
                        .size(11)
                        .font(theme::semibold())
                        .color(p.muted),
                    text(value).size(12).color(p.text),
                ]
                .spacing(8),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::card_alt(p)),
        );
    }
    container(content)
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card(p))
        .into()
}

fn log_view(state: &AppState, p: theme::Palette) -> Element<'_, Message> {
    let Some(task) = &state.task else {
        return container(text("No task selected").size(12).color(p.muted))
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::card(p))
            .into();
    };
    let samples: Vec<u64> = task
        .speed_history
        .iter()
        .map(|speed| *speed as u64)
        .collect();
    let graph = crate::views::log_tab::log_lines(&samples, 1);
    container(
        column![
            text("Log").size(16).font(theme::semibold()).color(p.text),
            container(
                text(graph.first().cloned().unwrap_or_default())
                    .size(20)
                    .color(p.accent)
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::card_alt(p)),
            text(format!(
                "{} files · {}",
                task.files.len(),
                state.error.clone().unwrap_or_default()
            ))
            .size(11)
            .color(p.muted),
        ]
        .spacing(10),
    )
    .padding(20)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::card(p))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn test_app() -> App {
        let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
        App {
            engine: Some(engine),
            _instance: None,
            state: AppState::default(),
            fatal: None,
            finish_acted: false,
        }
    }

    fn pump_until(app: &mut App, predicate: impl Fn(&App) -> bool) {
        for _ in 0..300 {
            let _ = App::update(app, Message::Poll);
            if predicate(app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("condition not met");
    }

    fn source(root: &std::path::Path, name: &str) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("a.txt"), b"x").unwrap();
        path
    }

    #[test]
    fn start_creates_a_task_and_queues_another_while_one_runs() {
        let dir = tempdir().unwrap();
        let mut app = test_app();
        app.state.source = Some(source(dir.path(), "a"));
        app.state.target = Some(dir.path().join("out-a"));
        let _ = App::update(&mut app, Message::Start);
        pump_until(&mut app, |app| app.state.tasks.len() == 1);

        app.state.source = Some(source(dir.path(), "b"));
        app.state.target = Some(dir.path().join("out-b"));
        let _ = App::update(&mut app, Message::Start);
        pump_until(&mut app, |app| app.state.tasks.len() == 2);
        assert_eq!(app.state.tasks.len(), 2);
    }

    #[test]
    fn options_tab_is_reachable_and_save_keeps_the_draft() {
        let mut app = test_app();
        let _ = App::update(&mut app, Message::Tab(Tab::Options));
        assert_eq!(app.state.tab, Tab::Options);
        app.state.preferences_draft.threads = 2;
        let _ = App::update(&mut app, Message::SavePreferences);
        assert_eq!(app.state.preferences.threads, 2);
    }

    #[test]
    fn column_resize_messages_update_and_reset_widths() {
        let mut app = test_app();
        let before = app.state.column_widths.status;
        let _ = App::update(&mut app, Message::ColumnResizeStart(0));
        let _ = App::update(&mut app, Message::ColumnResizeMove(100.0));
        let _ = App::update(&mut app, Message::ColumnResizeMove(120.0));
        assert_eq!(app.state.column_widths.status, before + 20.0);
        let _ = App::update(&mut app, Message::ColumnResizeEnd);
        assert!(app.state.resizing_column.is_none());
        let _ = App::update(&mut app, Message::ResetColumnWidths);
        assert_eq!(app.state.column_widths.status, before);
    }

    #[test]
    fn theme_toggle_sets_explicit_mode_and_persists() {
        let mut app = test_app();
        let _ = App::update(
            &mut app,
            Message::SystemThemeChanged(iced::theme::Mode::Dark),
        );
        assert_eq!(app.state.mode(), theme::Mode::Dark);
        let _ = App::update(&mut app, Message::ToggleTheme);
        assert_eq!(app.state.mode(), theme::Mode::Light);
        assert_eq!(app.state.preferences.ui_theme, UiTheme::Light);
        let _ = App::update(&mut app, Message::ToggleTheme);
        assert_eq!(app.state.mode(), theme::Mode::Dark);
        assert_eq!(app.state.preferences.ui_theme, UiTheme::Dark);
    }

    #[test]
    fn short_text_truncates_only_long_values() {
        assert_eq!(short_text("/tmp/a", 30), "/tmp/a");
        let shortened = short_text(&"x".repeat(40), 10);
        assert_eq!(shortened.chars().count(), 10);
        assert!(shortened.ends_with('…'));
    }

    #[test]
    fn manual_scroll_pauses_auto_scroll() {
        let mut app = test_app();
        assert!(app.state.auto_scroll);
        let _ = App::update(
            &mut app,
            Message::FilesScrolled {
                offset: 200.0,
                viewport_h: 300.0,
            },
        );
        assert!(!app.state.auto_scroll);
    }

    #[test]
    fn move_operation_removes_source_after_copy() {
        let dir = tempdir().unwrap();
        let mut app = test_app();
        let source_dir = source(dir.path(), "a");
        let target_dir = dir.path().join("out");
        app.state.source = Some(source_dir.clone());
        app.state.target = Some(target_dir.clone());
        let _ = App::update(&mut app, Message::ToggleOperation);
        assert_eq!(app.state.operation, TaskKind::Move);
        let _ = App::update(&mut app, Message::Start);
        pump_until(&mut app, |app| {
            app.state
                .tasks
                .iter()
                .any(|task| task.state == TaskState::Done)
        });
        assert!(!source_dir.join("a.txt").exists());
        assert!(target_dir.join("a/a.txt").exists());
    }
}
