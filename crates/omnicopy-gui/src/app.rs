use crate::format::{format_bytes, format_eta, format_speed};
use crate::single_instance::{InstanceLock, LockError};
use crate::theme;
use iced::widget::{button, checkbox, column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Element, Length, Subscription, Task, Theme};
use omnicopy_core::checksum::{extension_for, parse_from_clipboard};
use omnicopy_core::engine::{
    ConflictFile, EngineEvent, EngineHandle, EntrySnapshot, TaskOutcome, TaskSummary, spawn,
};
use omnicopy_core::model::{
    ConflictPolicy, EntryId, EntryKind, EntryStatus, HashAlgorithm, NewTask, OnFinish, PathMode,
    Preferences, TaskId, TaskKind, TaskState, Totals,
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
    FilesScrolled {
        offset: f32,
        viewport_h: f32,
    },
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
                    if let Some(&index) = task.index.get(&row.id) {
                        task.files[index] = row;
                    } else {
                        task.index.insert(row.id, task.files.len());
                        task.files.push(row);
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
            } => {
                if let Some(task) = self.task.as_mut()
                    && task.id == task_id
                {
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
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        match open_engine() {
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
        }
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
            Message::FilesScrolled { offset, viewport_h } => {
                state.state.file_scroll_y = offset.max(0.0);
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
            Message::RowSelected(_) => {}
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
            Tab::Options => options_view(&state.state),
            Tab::Target => crate::views::target_tab::view(&state.state),
            Tab::Status => status_view(&state.state),
            Tab::Log => log_view(&state.state),
            Tab::About => about_view(),
        };
        let main = column![tabs(), content]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(12);

        let mut root = column![toolbar(&state.state)].spacing(0);
        if let Some(error) = &state.state.error {
            root = root.push(text(error.clone()).size(12));
        }
        if let Some(conflict) = &state.state.conflict {
            root = root.push(conflict_view(conflict));
        }
        root = root.push(row![sidebar, main].height(Length::Fill));
        root.into()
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
        kind: TaskKind::Copy,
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

fn toolbar(state: &AppState) -> Element<'_, Message> {
    let on_finish_label = match state.preferences_draft.on_finish {
        OnFinish::KeepOpen => "On finish: keep open",
        OnFinish::CloseApp => "On finish: close app",
        OnFinish::Shutdown => "On finish: shutdown",
        OnFinish::Sleep => "On finish: sleep",
        OnFinish::Hibernate => "On finish: hibernate",
    };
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
            button("Source").on_press(Message::PickSource),
            button("Target").on_press(Message::PickTarget),
            button("Start").on_press(Message::Start),
            button("Test").on_press(Message::TestSources),
            button("Verify").on_press(Message::VerifyTask),
            button(text(on_finish_label)).on_press(Message::CycleOnFinish),
            button(if state.preferences_draft.verify_after_copy {
                "Verify: on"
            } else {
                "Verify: off"
            })
            .on_press(Message::ToggleVerify),
            text(status).size(12),
            text(format_eta(
                state.task.as_ref().and_then(|task| task.eta_secs)
            ))
            .size(12),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(12)
    .width(Length::Fill)
    .into()
}

fn sidebar_view(state: &AppState) -> Element<'_, Message> {
    let mut content = column![text("Tasks").size(14)].spacing(6);
    for task in &state.tasks {
        let selected = state.selected == Some(task.id);
        let label = format!("{}  #{}", state_label(task.state), task.id);
        let mut entry = button(text(label).size(12)).width(Length::Fill);
        if !selected {
            entry = entry.on_press(Message::SelectTask(task.id));
        }
        content = content.push(entry);
    }
    if state.tasks.is_empty() {
        content = content.push(text("No tasks yet").size(12));
    }
    if let Some(selected) = state.selected {
        let selected_state = state
            .tasks
            .iter()
            .find(|task| task.id == selected)
            .map(|task| task.state);
        match selected_state {
            Some(state) if state.is_terminal() => {
                content =
                    content.push(button("Delete selected").on_press(Message::DeleteTask(selected)));
                content = content.push(button("Retry failed").on_press(Message::RetryFailed));
                content = content.push(button("Export report").on_press(Message::ExportReport));
                content = content.push(button("Save checksums").on_press(Message::SaveChecksums));
                content = content
                    .push(button("Verify from clipboard").on_press(Message::VerifyFromClipboard));
            }
            Some(_) => {
                content =
                    content.push(button("Cancel selected").on_press(Message::CancelTask(selected)));
            }
            None => {}
        }
    }
    content = content.push(button("Clear history").on_press(Message::ClearHistory));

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
                    text(format!("{} files", task.totals.files)).size(11),
                ]
                .spacing(6),
            )
            .padding(8),
        );
    }
    if let Some(source) = &state.source {
        content = content.push(text(format!("From: {}", source.display())).size(11));
    }
    if let Some(target) = &state.target {
        content = content.push(text(format!("To: {}", target.display())).size(11));
    }
    scrollable(content).height(Length::Fill).into()
}

fn tabs() -> Element<'static, Message> {
    row![
        button(text("File List")).on_press(Message::Tab(Tab::FileList)),
        button(text("Target")),
        button(text("Options")).on_press(Message::Tab(Tab::Options)),
        button(text("Status")).on_press(Message::Tab(Tab::Status)),
        button(text("Log")).on_press(Message::Tab(Tab::Log)),
        button(text("About")).on_press(Message::Tab(Tab::About)),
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
    column![
        row![
            text("Source").width(70).size(12),
            text(source).width(Length::Fill).size(12),
            text(format!("{:.1}%", task.progress * 100.0)).size(12),
        ]
        .spacing(12),
        progress_bar(0.0..=1.0, task.progress),
        row![
            text("Target").width(70).size(12),
            text(target).width(Length::Fill).size(12),
            text(format_speed(task.speed_bps)).size(12),
            text(format_eta(task.eta_secs)).size(12),
        ]
        .spacing(12),
        progress_bar(0.0..=1.0, task.progress),
        row![
            text(format!(
                "{} / {}",
                format_bytes(task.bytes_done),
                format_bytes(task.bytes_total)
            ))
            .size(13),
            text(format!(
                "{} done / {} files",
                task.files_done, task.totals.files
            ))
            .size(13),
            text(format!("{} failed", task.files_failed)).size(13),
            text(format!("{} skipped", task.files_skipped)).size(13),
            text(label).size(13),
        ]
        .spacing(16),
        row![
            button("Pause").on_press_maybe(control.can_pause().then_some(Message::Pause)),
            button("Resume").on_press_maybe(control.can_resume().then_some(Message::Resume)),
            button("Skip").on_press_maybe(control.can_skip().then_some(Message::Skip)),
            button("Stop").on_press_maybe(control.can_stop().then_some(Message::Stop)),
            row![
                checkbox(state.preferences_draft.verify_after_copy)
                    .on_toggle(|_| Message::ToggleVerify),
                text("Verify").size(12),
            ]
            .spacing(4),
            row![checkbox(false), text("Unattended").size(12)].spacing(4),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(10)
    .padding(16)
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
) -> Element<'static, Message> {
    button(label)
        .on_press(Message::ResolveConflict {
            policy,
            apply_to_all,
        })
        .into()
}

fn conflict_view(conflict: &ConflictView) -> Element<'_, Message> {
    column![
        text("Destination file already exists").size(16),
        row![
            text("Incoming").width(80),
            text(conflict.incoming.path.display().to_string()).width(Length::Fill),
            text(format_bytes(conflict.incoming.size)),
        ]
        .spacing(8),
        row![
            text("Existing").width(80),
            text(conflict.existing.path.display().to_string()).width(Length::Fill),
            text(format_bytes(conflict.existing.size)),
        ]
        .spacing(8),
        row![
            resolve_button("Overwrite", ConflictPolicy::Overwrite, false),
            resolve_button("Overwrite all", ConflictPolicy::Overwrite, true),
            resolve_button("Skip", ConflictPolicy::Skip, false),
            resolve_button("Skip all", ConflictPolicy::Skip, true),
            resolve_button("Keep both", ConflictPolicy::KeepBoth, false),
        ]
        .spacing(6),
        row![
            resolve_button("Overwrite older", ConflictPolicy::OverwriteOlder, true),
            resolve_button("Replace smaller", ConflictPolicy::OverwriteSmaller, true),
            resolve_button(
                "Replace if size differs",
                ConflictPolicy::OverwriteDifferentSize,
                true
            ),
        ]
        .spacing(6),
        row![
            resolve_button("Rename incoming", ConflictPolicy::RenameIncoming, true),
            resolve_button("Rename target", ConflictPolicy::RenameTarget, true),
            resolve_button(
                "Rename older target",
                ConflictPolicy::RenameTargetOlder,
                true
            ),
            resolve_button(
                "Rename different time",
                ConflictPolicy::RenameTargetDifferentTime,
                true
            ),
        ]
        .spacing(6),
    ]
    .spacing(8)
    .padding(12)
    .into()
}

fn options_view(state: &AppState) -> Element<'_, Message> {
    let draft = &state.preferences_draft;
    column![
        text("Preferences").size(18),
        row![
            checkbox(draft.verify_after_copy).on_toggle(|_| Message::ToggleVerify),
            text("Verify after copy").size(13),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        button(text(format!("Threads: {}", draft.threads))).on_press(Message::CycleThreads),
        button(text(format!("Hash: {}", hash_label(draft.algorithm)))).on_press(Message::CycleHash),
        button(text(format!(
            "History: {}",
            history_label(draft.history_days)
        )))
        .on_press(Message::CycleHistory),
        button(text(format!(
            "Collision: {}",
            conflict_label(draft.collision_policy)
        )))
        .on_press(Message::CycleConflict),
        button("Save preferences").on_press(Message::SavePreferences),
        text("These defaults apply to new tasks; a running task keeps its options.").size(12),
    ]
    .spacing(12)
    .padding(16)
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

fn about_view() -> Element<'static, Message> {
    let mut content = column![text("About OmniCopy").size(16)].spacing(6);
    for (label, value) in crate::views::about::about_lines() {
        content =
            content.push(row![text(label).width(90).size(12), text(value).size(12),].spacing(8));
    }
    container(content).padding(16).into()
}

fn status_view(state: &AppState) -> Element<'_, Message> {
    let Some(task) = &state.task else {
        return container(text("No task selected")).padding(24).into();
    };
    let mut content = column![text("Status").size(16)].spacing(6);
    for (label, value) in crate::views::status_tab::status_lines(task) {
        content =
            content.push(row![text(label).width(120).size(12), text(value).size(12)].spacing(8));
    }
    container(content).padding(16).into()
}

fn log_view(state: &AppState) -> Element<'_, Message> {
    let Some(task) = &state.task else {
        return container(text("No task selected")).padding(24).into();
    };
    let samples: Vec<u64> = task
        .speed_history
        .iter()
        .map(|speed| *speed as u64)
        .collect();
    let graph = crate::views::log_tab::log_lines(&samples, 1);
    column![
        text("Log").size(16),
        text(graph.first().cloned().unwrap_or_default()).size(20),
        text(format!(
            "{} files · {}",
            task.files.len(),
            state.error.clone().unwrap_or_default()
        ))
        .size(12),
    ]
    .spacing(8)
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
}
