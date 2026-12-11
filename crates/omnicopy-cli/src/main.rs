use clap::{Parser, Subcommand};
use omnicopy_core::engine::{EngineEvent, EngineHandle, TaskOutcome, spawn};
use omnicopy_core::model::{
    ConflictPolicy, CopyOptions, HashAlgorithm, NewTask, PathMode, TaskKind,
};
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "omnicopy", version, about = "Fast, verifiable file copy")]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// One JSON object per event on stdout
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true)]
    hash: Option<String>,
    #[arg(long, global = true)]
    threads: Option<usize>,
    #[arg(long, global = true)]
    no_verify: bool,
    #[arg(long, global = true)]
    skip_all: bool,
    #[arg(long, global = true)]
    overwrite_all: bool,
    #[arg(long, global = true)]
    overwrite_older: bool,
    #[arg(long, global = true)]
    overwrite_diff_size: bool,
    #[arg(long, global = true)]
    rename_copied: bool,
    #[arg(long, global = true)]
    rename_destination: bool,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Copy sources into a target directory
    Copy {
        /// Sources, or the target last when --target is omitted
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(short = 't', long = "target")]
        target: Option<PathBuf>,
        #[arg(long, hide = true)]
        data_dir: Option<PathBuf>,
    },
    /// Move sources into a target directory
    Move {
        sources: Vec<PathBuf>,
        #[arg(short = 't', long = "target")]
        target: PathBuf,
        #[arg(long, hide = true)]
        data_dir: Option<PathBuf>,
    },
    /// Read sources and compute checksums without writing anything
    Test {
        sources: Vec<PathBuf>,
        #[arg(long, hide = true)]
        data_dir: Option<PathBuf>,
    },
    /// Verify a checksum file against a target directory
    Verify {
        checksum_file: PathBuf,
        #[arg(short = 't', long = "target")]
        target: PathBuf,
        #[arg(long)]
        source: Option<PathBuf>,
        /// Detection order: file extension, --hash, then SHA-256 for a bare 64-hex hash
        #[arg(short = 'a', long, hide = true, value_name = "HASH")]
        algorithm: Option<String>,
        #[arg(long, hide = true)]
        data_dir: Option<PathBuf>,
    },
    /// Save a checksum file for a source tree
    SaveHashes {
        sources: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        out: PathBuf,
        #[arg(long, hide = true)]
        data_dir: Option<PathBuf>,
    },
}

fn algorithm(name: &str) -> Option<HashAlgorithm> {
    match name.to_ascii_lowercase().as_str() {
        "crc32" | "crc" => Some(HashAlgorithm::Crc32),
        "md5" => Some(HashAlgorithm::Md5),
        "sha1" => Some(HashAlgorithm::Sha1),
        "sha256" => Some(HashAlgorithm::Sha256),
        "blake3" => Some(HashAlgorithm::Blake3),
        _ => None,
    }
}

fn data_dir(cli: &Cli) -> Option<PathBuf> {
    match &cli.command {
        Command::Copy { data_dir, .. }
        | Command::Move { data_dir, .. }
        | Command::Test { data_dir, .. }
        | Command::Verify { data_dir, .. }
        | Command::SaveHashes { data_dir, .. } => data_dir.clone(),
    }
}

fn policy(cli: &Cli) -> ConflictPolicy {
    if cli.skip_all {
        ConflictPolicy::Skip
    } else if cli.overwrite_older {
        ConflictPolicy::OverwriteOlder
    } else if cli.overwrite_diff_size {
        ConflictPolicy::OverwriteDifferentSize
    } else if cli.rename_copied {
        ConflictPolicy::RenameIncoming
    } else if cli.rename_destination {
        ConflictPolicy::RenameTarget
    } else {
        ConflictPolicy::Overwrite
    }
}

fn options(cli: &Cli) -> CopyOptions {
    let mut options = CopyOptions {
        verify_after_copy: !cli.no_verify,
        collision_policy: policy(cli),
        ..CopyOptions::default()
    };
    if let Some(hash) = cli.hash.as_deref().and_then(algorithm) {
        options.algorithm = hash;
    }
    if let Some(threads) = cli.threads {
        options.threads = threads.max(1);
    }
    options
}

fn validate(cli: &Cli) -> Result<(), String> {
    if let Some(hash) = &cli.hash
        && algorithm(hash).is_none()
    {
        return Err(format!(
            "unknown hash '{hash}' (crc32, md5, sha1, sha256, blake3)"
        ));
    }
    if let Command::Verify {
        algorithm: Some(name),
        ..
    } = &cli.command
        && algorithm(name).is_none()
    {
        return Err(format!(
            "unknown algorithm '{name}' (crc32, md5, sha1, sha256, blake3)"
        ));
    }
    Ok(())
}

fn event_json(event: &EngineEvent) -> serde_json::Value {
    match event {
        EngineEvent::TaskCreated { task_id, state } => serde_json::json!({
            "event": "TaskCreated", "task_id": task_id, "state": state.as_str()
        }),
        EngineEvent::TaskStateChanged { task_id, state } => serde_json::json!({
            "event": "TaskStateChanged", "task_id": task_id, "state": state.as_str()
        }),
        EngineEvent::ScanProgress {
            task_id,
            files,
            bytes,
        } => serde_json::json!({
            "event": "ScanProgress", "task_id": task_id, "files": files, "bytes": bytes
        }),
        EngineEvent::EntriesLoaded { task_id, entries } => serde_json::json!({
            "event": "EntriesLoaded", "task_id": task_id, "count": entries.len()
        }),
        EngineEvent::EntryUpdated { task_id, entry } => serde_json::json!({
            "event": "EntryUpdated", "task_id": task_id, "path": entry.relative_path,
            "status": entry.status.as_str(), "error": entry.error_message
        }),
        EngineEvent::EntryDestRenamed {
            task_id,
            entry_id,
            dest_path,
        } => serde_json::json!({
            "event": "EntryDestRenamed", "task_id": task_id, "entry_id": entry_id, "path": dest_path
        }),
        EngineEvent::Progress {
            task_id,
            bytes_done,
            bytes_total,
            files_done,
            files_failed,
            ..
        } => serde_json::json!({
            "event": "Progress", "task_id": task_id, "bytes_done": bytes_done,
            "bytes_total": bytes_total, "files_done": files_done, "files_failed": files_failed
        }),
        EngineEvent::ConflictRequested {
            task_id,
            entry_id,
            incoming,
            existing,
        } => serde_json::json!({
            "event": "ConflictRequested", "task_id": task_id, "entry_id": entry_id,
            "incoming": incoming.path, "existing": existing.path
        }),
        EngineEvent::TaskList { tasks } => serde_json::json!({
            "event": "TaskList", "tasks": tasks.len()
        }),
        EngineEvent::TaskSelected { task_id } => serde_json::json!({
            "event": "TaskSelected", "task_id": task_id
        }),
        EngineEvent::PreferencesChanged { .. } => {
            serde_json::json!({ "event": "PreferencesChanged" })
        }
        EngineEvent::Targets { favorites, recents } => {
            serde_json::json!({ "event": "Targets", "favorites": favorites, "recents": recents })
        }
        EngineEvent::QueueIdle { idle } => {
            serde_json::json!({ "event": "QueueIdle", "idle": idle })
        }
        EngineEvent::LogLine { task_id, line } => serde_json::json!({
            "event": "LogLine", "task_id": task_id, "line": line
        }),
        EngineEvent::TaskFinished { task_id, outcome } => serde_json::json!({
            "event": "TaskFinished", "task_id": task_id,
            "outcome": match outcome {
                TaskOutcome::Success => "success",
                TaskOutcome::CompletedWithErrors => "completed_with_errors",
                TaskOutcome::Cancelled => "cancelled",
                TaskOutcome::Failed => "failed",
            }
        }),
    }
}

fn run_task(engine: &EngineHandle, task_id: i64, cli: &Cli) -> i32 {
    let fallback = policy(cli);
    loop {
        let Some(event) = engine.next_event(Duration::from_secs(3600)) else {
            return 1;
        };
        if cli.json {
            println!("{}", event_json(&event));
        }
        match event {
            EngineEvent::ConflictRequested {
                task_id, entry_id, ..
            } => {
                let _ = engine.resolve_conflict(task_id, entry_id, fallback, false);
            }
            EngineEvent::LogLine { line, .. } if !cli.json => eprintln!("{line}"),
            EngineEvent::EntryUpdated { entry, .. } if !cli.json => {
                if entry.status == omnicopy_core::model::EntryStatus::Error {
                    eprintln!(
                        "error: {}: {:?}",
                        entry.relative_path.display(),
                        entry.error_message
                    );
                }
            }
            EngineEvent::TaskFinished {
                task_id: finished,
                outcome,
            } if finished == task_id => {
                return match outcome {
                    TaskOutcome::Success => 0,
                    TaskOutcome::CompletedWithErrors => 2,
                    TaskOutcome::Cancelled => 3,
                    TaskOutcome::Failed => 1,
                };
            }
            _ => {}
        }
    }
}

fn run_cli() -> i32 {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error)
            if error.kind() == clap::error::ErrorKind::DisplayVersion
                || error.kind() == clap::error::ErrorKind::DisplayHelp =>
        {
            print!("{error}");
            return 0;
        }
        Err(error) => {
            eprintln!("{error}");
            return 1;
        }
    };
    if let Err(error) = validate(&cli) {
        eprintln!("{error}");
        return 1;
    }
    let data_dir = match data_dir(&cli) {
        Some(dir) => dir,
        None => match directories::ProjectDirs::from("dev", "OmniCopy", "OmniCopy") {
            Some(dirs) => dirs.data_dir().to_path_buf(),
            None => {
                eprintln!("no data directory available");
                return 1;
            }
        },
    };
    if let Err(error) = std::fs::create_dir_all(&data_dir) {
        eprintln!("cannot create {}: {error}", data_dir.display());
        return 1;
    }
    let store = match Store::open(&data_dir.join("omnicopy.db")) {
        Ok(store) => store,
        Err(omnicopy_core::store::StoreError::Locked) => {
            eprintln!("another OmniCopy instance is using {}", data_dir.display());
            return 4;
        }
        Err(error) => {
            eprintln!("cannot open the database: {error}");
            return 1;
        }
    };
    let engine = match spawn(store, Arc::new(SystemPlatform)) {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("cannot start the engine: {error}");
            return 1;
        }
    };
    let _ = engine.recover();

    match &cli.command {
        Command::Copy { paths, target, .. } => {
            let (sources, target) = if let Some(target) = target {
                (paths.clone(), target.clone())
            } else if paths.len() >= 2 {
                (
                    paths[..paths.len() - 1].to_vec(),
                    paths[paths.len() - 1].clone(),
                )
            } else {
                eprintln!("copy needs a target");
                return 1;
            };
            let task = NewTask {
                kind: TaskKind::Copy,
                sources,
                targets: vec![target.clone()],
                options: options(&cli),
                path_mode: PathMode::AppendName,
            };
            match engine.create_task(task) {
                Ok(id) => run_task(&engine, id, &cli),
                Err(error) => {
                    eprintln!("{error}");
                    1
                }
            }
        }
        Command::Move { .. } => {
            eprintln!("move is not supported in this build");
            1
        }
        Command::Test { sources, .. } => match engine.test(sources.clone()) {
            Ok(id) => run_task(&engine, id, &cli),
            Err(error) => {
                eprintln!("{error}");
                1
            }
        },
        Command::Verify {
            checksum_file,
            target,
            ..
        } => {
            let algorithm = cli.hash.as_deref().and_then(algorithm);
            match engine.verify_checksum_file_at(
                0,
                checksum_file.clone(),
                algorithm,
                Some(target.clone()),
            ) {
                Ok(verdict) => {
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::json!({
                                "event": "ChecksumVerdict",
                                "checked": verdict.checked,
                                "mismatched": verdict.mismatched,
                                "missing": verdict.missing,
                                "parse_error": verdict.parse_error,
                                "root": target,
                            })
                        );
                    } else {
                        eprintln!(
                            "checksum verification: {} checked, {} mismatched, {} missing",
                            verdict.checked, verdict.mismatched, verdict.missing
                        );
                    }
                    if verdict.failed() { 2 } else { 0 }
                }
                Err(error) => {
                    eprintln!("{error}");
                    1
                }
            }
        }
        Command::SaveHashes { sources, out, .. } => {
            let task = NewTask {
                kind: TaskKind::Test,
                sources: sources.clone(),
                targets: vec![out.parent().map(PathBuf::from).unwrap_or_default()],
                options: options(&cli),
                path_mode: PathMode::AppendName,
            };
            let id = match engine.create_task(task) {
                Ok(id) => id,
                Err(error) => {
                    eprintln!("{error}");
                    return 1;
                }
            };
            let scanned = run_task(&engine, id, &cli);
            if scanned > 2 {
                return scanned;
            }
            let algorithm = cli
                .hash
                .as_deref()
                .and_then(algorithm)
                .unwrap_or(HashAlgorithm::Sha256);
            let _ = engine.save_checksums(id, out.clone(), algorithm, true);
            let mut exit = scanned;
            while let Some(event) = engine.next_event(Duration::from_secs(30)) {
                if cli.json {
                    println!("{}", event_json(&event));
                }
                if let EngineEvent::LogLine { line, .. } = event {
                    if line.contains("could not write checksums") {
                        exit = 1;
                        break;
                    }
                    if line.contains("checksums written") {
                        break;
                    }
                }
            }
            if !cli.json {
                eprintln!("checksums written to {}", out.display());
            }
            exit
        }
    }
}

fn main() {
    // Explicit exit with the documented code.
    std::process::exit(run_cli());
}
