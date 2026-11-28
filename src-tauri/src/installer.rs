//! One "Install" click for one brand: download everything, prepare, then run
//! every privileged step after a single password prompt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pm_core::batch::{self, LogEvent};
use pm_core::download::{self, Progress};
use pm_core::plan::{self, FollowUp, Job};
use pm_core::scan;
use pm_core::settings::{AMPLE, SONNOX};
use pm_core::{ample, library, sonnox, Format};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Semaphore;

use crate::ctx::{now, AppCtx};

#[derive(Debug, Clone, Deserialize)]
pub struct InstallRequest {
    pub vendor: String,
    pub codes: Vec<String>,
    pub plugins: bool,
    pub libraries: bool,
    /// Installers you already downloaded, by product code (used instead of downloading).
    #[serde(default)]
    pub local_files: BTreeMap<String, PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
struct DownloadEvent<'a> {
    vendor: &'a str,
    code: &'a str,
    part: &'a str,
    downloaded: u64,
    total: Option<u64>,
    state: &'a str,
    message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct PhaseEvent<'a> {
    phase: &'a str,
    detail: String,
}

#[derive(Debug, Clone, Serialize)]
struct StepEvent {
    index: usize,
    total: usize,
    label: String,
    product: String,
    state: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Failure {
    pub code: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Finished {
    pub vendor: String,
    pub succeeded: Vec<String>,
    pub failed: Vec<Failure>,
    pub notes: Vec<String>,
    pub follow_ups: Vec<String>,
}

/// A remote file to download for one product.
#[derive(Debug, Clone)]
pub(crate) struct Remote {
    part: &'static str,
    url: String,
    file_name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Item {
    code: String,
    name: String,
    remotes: Vec<Remote>,
    /// Ample: what to remember after success.
    plugin_version: Option<String>,
    library_file: Option<String>,
}

pub(crate) fn phase(app: &AppHandle, phase: &str, detail: impl Into<String>) {
    let _ = app.emit("install-phase", PhaseEvent { phase, detail: detail.into() });
}

/// Start an install in the background. Returns at once; progress comes as events.
pub fn start(app: AppHandle, req: InstallRequest) -> Result<(), String> {
    let ctx = app.state::<AppCtx>();
    if ctx.busy.swap(true, Ordering::SeqCst) {
        return Err("An install is already running.".into());
    }
    ctx.cancel.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        let vendor = req.vendor.clone();
        let result = run(&app, req).await;
        let ctx = app.state::<AppCtx>();
        ctx.busy.store(false, Ordering::SeqCst);
        let done = result.unwrap_or_else(|e| Finished {
            vendor,
            failed: vec![Failure { code: String::new(), reason: e }],
            ..Default::default()
        });
        let _ = app.emit("install-finished", done);
        phase(&app, "idle", "");
    });
    Ok(())
}

fn items_for(app: &AppHandle, req: &InstallRequest) -> Result<Vec<Item>, String> {
    let ctx = app.state::<AppCtx>();
    let settings = ctx.settings();
    let s = ctx.state.lock().expect("state lock");
    let mut items = Vec::new();
    match req.vendor.as_str() {
        AMPLE => {
            let acc = s.ample_account.as_ref().ok_or("Sign in to Ample Sound first.")?;
            for p in acc.products.iter().filter(|p| req.codes.contains(&p.code)) {
                let mut remotes = Vec::new();
                if let (true, Some(f)) = (req.plugins, &p.mac_plugin) {
                    remotes.push(Remote { part: "plugin", url: f.url.clone(), file_name: f.file_name.clone() });
                }
                if let (true, Some(f)) = (req.libraries, &p.library) {
                    remotes.push(Remote { part: "library", url: f.url.clone(), file_name: f.file_name.clone() });
                }
                items.push(Item {
                    code: p.code.clone(),
                    name: p.name.clone(),
                    remotes,
                    plugin_version: p.mac_plugin.as_ref().and_then(|f| f.version.clone()),
                    library_file: p.library.as_ref().map(|f| f.file_name.clone()),
                });
            }
        }
        SONNOX => {
            let feed = s.sonnox_feed.as_ref().ok_or("Check Sonnox for updates first.")?;
            let want_dsp = settings.vendor(SONNOX).install_aax_dsp;
            for p in sonnox::catalog(feed).iter().filter(|p| req.codes.contains(&p.id)) {
                let mut remotes = Vec::new();
                if let Some(n) = &p.native {
                    remotes.push(Remote { part: "plugin", url: n.url.clone(), file_name: n.file_name.clone() });
                }
                if let Some(d) = &p.dsp {
                    if want_dsp || p.native.is_none() {
                        remotes.push(Remote { part: "dsp", url: d.url.clone(), file_name: d.file_name.clone() });
                    }
                }
                items.push(Item {
                    code: p.id.clone(),
                    name: p.name.clone(),
                    remotes,
                    plugin_version: None,
                    library_file: None,
                });
            }
        }
        other => return Err(format!("Unknown brand: {other}")),
    }
    if items.is_empty() {
        return Err("Nothing selected.".into());
    }
    Ok(items)
}

/// The administrator helper for one install session: started once (one
/// password prompt), then fed each product's steps as its download finishes.
struct RootSession {
    dir: PathBuf,
    writer: Option<std::fs::File>,
    exited: Arc<std::sync::atomic::AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    next: usize,
}

impl RootSession {
    fn new(dir: PathBuf) -> Self {
        RootSession {
            dir,
            writer: None,
            exited: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            error: Arc::new(Mutex::new(None)),
            next: 0,
        }
    }

    /// Ask for the password (first time only) and connect to the helper.
    async fn ensure_started(&mut self, app: &AppHandle) -> Result<(), String> {
        if self.writer.is_some() {
            return Ok(());
        }
        pm_core::worker::prepare(&self.dir).map_err(|e| e.to_string())?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let (dir, exited, error) = (self.dir.clone(), self.exited.clone(), self.error.clone());
        phase(app, "waiting_password", "Enter your Mac password once for this batch");
        std::thread::spawn(move || {
            let out = std::process::Command::new("/usr/bin/osascript")
                .args([
                    "-e",
                    "on run argv",
                    "-e",
                    "do shell script quoted form of (item 1 of argv) & \" --root-worker \" & quoted form of (item 2 of argv) with prompt \"Plugin Manager needs your password to install plugins.\" with administrator privileges",
                    "-e",
                    "end run",
                ])
                .arg(&exe)
                .arg(&dir)
                .output();
            match out {
                Ok(o) if !o.status.success() => {
                    let err = String::from_utf8_lossy(&o.stderr).to_string();
                    *error.lock().expect("error lock") = Some(if err.contains("-128") {
                        "Installation cancelled (password prompt closed).".into()
                    } else {
                        format!("The administrator helper stopped: {}", err.trim())
                    });
                }
                Err(e) => *error.lock().expect("error lock") = Some(e.to_string()),
                _ => {}
            }
            exited.store(true, Ordering::SeqCst);
        });
        let (dir, exited) = (self.dir.clone(), self.exited.clone());
        let w = tauri::async_runtime::spawn_blocking(move || {
            pm_core::worker::open_writer(&dir, || exited.load(Ordering::SeqCst))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| self.error.lock().expect("error lock").clone().unwrap_or_else(|| e.to_string()))?;
        self.writer = Some(w);
        Ok(())
    }

    /// Send steps to the helper and wait for each result.
    async fn run_steps(&mut self, app: &AppHandle, steps: &[batch::Step]) -> Result<(Vec<Option<bool>>, StepOutputs), String> {
        use std::io::Write;
        self.ensure_started(app).await?;
        phase(app, "installing", steps.first().map(|s| s.label.split(':').next().unwrap_or("").to_string()).unwrap_or_default());
        let first = self.next;
        {
            let w = self.writer.as_mut().expect("started");
            for st in steps {
                w.write_all(pm_core::worker::encode(self.next, &st.op).as_bytes()).map_err(|e| e.to_string())?;
                self.next += 1;
            }
            w.flush().map_err(|e| e.to_string())?;
        }
        let log = pm_core::worker::log_path(&self.dir);
        let mut ok: Vec<Option<bool>> = vec![None; steps.len()];
        let mut announced: BTreeSet<usize> = BTreeSet::new();
        loop {
            let text = tokio::fs::read_to_string(&log).await.unwrap_or_default();
            for ev in text.lines().filter_map(batch::parse_log_line) {
                let (idx, state) = match ev {
                    LogEvent::Begin { step } => (step, "running"),
                    LogEvent::Ok { step } => (step, "ok"),
                    LogEvent::Fail { step, .. } => (step, "failed"),
                    LogEvent::Done { .. } => continue,
                };
                if idx < first || idx >= first + steps.len() {
                    continue;
                }
                let local = idx - first;
                if state != "running" {
                    ok[local] = Some(state == "ok");
                }
                if announced.insert(idx * 3 + if state == "running" { 0 } else { 1 }) {
                    let s = &steps[local];
                    let _ = app.emit(
                        "install-step",
                        StepEvent { index: idx, total: 0, label: s.label.clone(), product: s.product.clone(), state },
                    );
                }
            }
            if ok.iter().all(|o| o.is_some()) {
                let outs = batch::step_outputs(&text)
                    .into_iter()
                    .filter(|(i, _)| *i >= first && *i < first + steps.len())
                    .map(|(i, o)| (i - first, o))
                    .collect();
                return Ok((ok, outs));
            }
            if self.exited.load(Ordering::SeqCst) {
                return Err(self.error.lock().expect("error lock").clone().unwrap_or_else(|| "the administrator helper stopped".into()));
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }

    /// End the session: closing the pipe makes the helper exit.
    fn finish(mut self) {
        self.writer.take();
        let log = pm_core::worker::log_path(&self.dir);
        let ctx_copy = log.with_file_name("last-install.log");
        let _ = std::fs::copy(&log, ctx_copy);
    }
}

/// A product whose downloads are done, waiting to be installed.
struct Ready {
    job: Job,
    done: tokio::sync::oneshot::Sender<()>,
}

async fn run(app: &AppHandle, req: InstallRequest) -> Result<Finished, String> {
    let ctx = app.state::<AppCtx>();
    let settings = ctx.settings();
    let vs = settings.vendor(&req.vendor);
    if vs.formats.is_empty() && req.plugins {
        return Err("Choose at least one plugin format in Settings.".into());
    }
    let items = items_for(app, &req)?;
    let mut finished = Finished { vendor: req.vendor.clone(), ..Default::default() };
    let session_dir = ctx.paths.work.join(chrono::Local::now().format("session-%Y%m%d-%H%M%S").to_string());

    // What was already installed before this batch (never pruned).
    let pre_existing: BTreeSet<PathBuf> = tauri::async_runtime::spawn_blocking(|| {
        Format::ALL
            .iter()
            .flat_map(|f| scan::scan_dir(*f, &f.system_dir(), 2))
            .map(|b| b.path)
            .collect()
    })
    .await
    .map_err(|e| e.to_string())?;

    // 1. Downloads. A product holds its slot until it is installed, so only a
    //    few downloaded installers sit on disk at any time.
    phase(app, "downloading", format!("{} product(s)", items.len()));
    let client = download::client();
    let permits = if req.vendor == SONNOX { 1 } else { settings.max_parallel_downloads.max(1) };
    let sem = Arc::new(Semaphore::new(permits));
    let failures: Arc<Mutex<Vec<Failure>>> = Arc::new(Mutex::new(Vec::new()));
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Ready>(64);
    let dl_dir = settings.download_dir.join(&req.vendor);

    for it in &items {
        let (app, client, sem, failures, tx) = (app.clone(), client.clone(), sem.clone(), failures.clone(), tx.clone());
        let cancel = ctx.cancel.clone();
        let vendor = req.vendor.clone();
        let it = it.clone();
        let local = req.local_files.get(&it.code).cloned();
        let keep = settings.keep_installers;
        let dl_dir = dl_dir.clone();
        tauri::async_runtime::spawn(async move {
            let _permit = sem.acquire_owned().await.expect("semaphore open");
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let mut job = Job {
                vendor: vendor.clone(),
                code: it.code.clone(),
                name: it.name.clone(),
                // Your own file, or "keep installers" on: copy, never move or delete.
                user_files: local.is_some() || keep,
                delete_unpacked_zips: !keep,
                plugin_pkg: local,
                dsp_pkg: None,
                library_zip: None,
            };
            if job.plugin_pkg.is_none() {
                for r in &it.remotes {
                    let emit = |state: &str, prog: Progress, message: Option<String>| {
                        let _ = app.emit(
                            "install-download",
                            DownloadEvent { vendor: &vendor, code: &it.code, part: r.part, downloaded: prog.downloaded, total: prog.total, state, message },
                        );
                    };
                    let zero = Progress { downloaded: 0, total: None };
                    emit("downloading", zero, None);
                    let dest = dl_dir.join(&r.file_name);
                    let result = if vendor == SONNOX {
                        crate::sonnox_web::download(&app, &r.url, &dest).await
                    } else {
                        download::download(&client, &r.url, &dest, cancel.clone(), |prog| emit("downloading", prog, None))
                            .await
                            .map_err(|e| e.to_string())
                    };
                    match result {
                        Ok(path) => {
                            emit("done", zero, None);
                            match r.part {
                                "plugin" => job.plugin_pkg = Some(path),
                                "dsp" => job.dsp_pkg = Some(path),
                                _ => job.library_zip = Some(path),
                            }
                        }
                        Err(e) => {
                            emit("failed", zero, Some(e.clone()));
                            failures.lock().expect("failures").push(Failure {
                                code: it.code.clone(),
                                reason: format!("{} download failed: {e}", r.part),
                            });
                        }
                    }
                }
            }
            if job.plugin_pkg.is_none() && job.dsp_pkg.is_none() && job.library_zip.is_none() {
                return;
            }
            // Hand over for installing, and keep the slot until it is installed.
            let (done, wait) = tokio::sync::oneshot::channel();
            if tx.send(Ready { job, done }).await.is_ok() {
                let _ = wait.await;
            }
        });
    }
    drop(tx);

    // 2. Install each product as soon as it is ready, then free its disk space.
    let mut session = RootSession::new(session_dir.clone());
    let mut fatal: Option<String> = None;
    let item_by_code: BTreeMap<String, Item> = items.iter().map(|i| (i.code.clone(), i.clone())).collect();
    while let Some(Ready { job, done }) = rx.recv().await {
        if fatal.is_some() || ctx.cancel.load(Ordering::SeqCst) {
            let _ = done.send(());
            continue;
        }
        let what = if job.library_zip.is_some() { "Unpacking the library for" } else { "Preparing" };
        phase(app, "preparing", format!("{what} {}", job.name));
        let work = session_dir.with_file_name(format!("job-{}", job.code));
        let (vs_c, job_c, work_c, pre_c) = (vs.clone(), job.clone(), work.clone(), pre_existing.clone());
        let names: Vec<(String, String)> = vec![(job.code.clone(), job.name.clone())];
        let plan = tauri::async_runtime::spawn_blocking(move || {
            let jobs = [job_c];
            let mut plan = plan::plan_batch(&jobs, &vs_c, &pre_c, &work_c);
            if jobs[0].vendor == AMPLE {
                link_found_libraries(&jobs, &vs_c, &names, &mut plan);
            }
            plan
        })
        .await
        .map_err(|e| e.to_string())?;
        finished.notes.extend(plan.notes.iter().cloned());
        let needs_follow_up = needs_follow_up_for(&plan.follow_ups, &job.code);
        let library_placed = plan.link_after.iter().any(|l| l.code == job.code);
        let library_failed = job.library_zip.is_some() && !library_placed && !needs_follow_up;

        let result = if plan.steps.is_empty() {
            Ok((Vec::new(), StepOutputs::new()))
        } else {
            session.run_steps(app, &plan.steps).await
        };
        match result {
            Err(e) => {
                // Password cancelled or helper gone: nothing else can install.
                finished.failed.push(Failure { code: job.code.clone(), reason: e.clone() });
                fatal = Some(e);
            }
            Ok((ok, outputs)) => {
                let all_ok = !plan.steps.is_empty() && ok.iter().all(|o| *o == Some(true));
                if all_ok || (plan.steps.is_empty() && (needs_follow_up || library_placed)) {
                    finished.succeeded.push(job.code.clone());
                    if library_failed {
                        let reason = plan
                            .notes
                            .iter()
                            .find(|n| n.starts_with(&format!("{}:", job.name)))
                            .cloned()
                            .unwrap_or_else(|| "the library could not be put in place".into());
                        finished.failed.push(Failure { code: job.code.clone(), reason: format!("library: {reason}") });
                    }
                    // Libraries put in place by the app: point the plugin at them.
                    for l in &plan.link_after {
                        let l = l.clone();
                        match tauri::async_runtime::spawn_blocking(move || plan::link_installed_library(&l)).await {
                            Ok(Ok(dir)) => finished.notes.push(format!("{}: library at {}", job.name, dir.display())),
                            Ok(Err(e)) => finished.notes.push(format!("{}: {e}", job.name)),
                            Err(e) => finished.notes.push(format!("{}: {e}", job.name)),
                        }
                    }
                    if job.vendor == AMPLE {
                        let it = &item_by_code[&job.code];
                        let lib_ok = library_placed;
                        ctx.update_state(|s| {
                            let rec = s.ample_installed.entry(job.code.clone()).or_default();
                            if job.plugin_pkg.is_some() {
                                rec.plugin_version = it.plugin_version.clone();
                            }
                            if lib_ok {
                                rec.library_file = it.library_file.clone();
                            }
                            rec.installed_at = Some(now());
                        })?;
                    }
                    // Free the space for the next downloads.
                    if !settings.keep_installers && !req.local_files.contains_key(&job.code) {
                        let lib = if library_failed { None } else { job.library_zip.as_ref() };
                        for f in [job.plugin_pkg.as_ref(), job.dsp_pkg.as_ref(), lib].into_iter().flatten() {
                            let _ = std::fs::remove_file(f);
                        }
                    }
                } else {
                    let failed: Vec<String> = plan
                        .steps
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| ok.get(*i).copied().flatten() != Some(true))
                        .map(|(i, s)| with_output(&s.label, outputs.get(&i)))
                        .collect();
                    let reason = if failed.is_empty() {
                        plan.notes
                            .iter()
                            .find(|n| n.starts_with(&format!("{}:", job.name)))
                            .cloned()
                            .unwrap_or_else(|| "nothing could be prepared".into())
                    } else {
                        format!("failed: {}", failed.join("; "))
                    };
                    finished.failed.push(Failure { code: job.code.clone(), reason });
                }
            }
        }

        for f in &plan.follow_ups {
            let FollowUp::OpenLibraryInstaller { code, app: installer, library_dir } = f;
            let _ = std::process::Command::new("/usr/bin/open").arg(installer).spawn();
            finished.follow_ups.push(format!(
                "{code}: the library installer opened. Choose {} as the location when it asks.",
                library_dir.display()
            ));
        }
        // The job folder holds the staged installers and unpacked library
        // package: removing it frees that space (kept if an installer app is
        // still running from it).
        if !needs_follow_up {
            let _ = std::fs::remove_dir_all(&work);
        }
        if !fatal.is_some() {
            phase(app, "downloading", "Waiting for the next download");
        }
        let _ = done.send(());
    }
    session.finish();
    let _ = std::fs::copy(pm_core::worker::log_path(&session_dir), ctx.paths.work.join("last-install.log"));
    let _ = std::fs::remove_dir_all(&session_dir);

    finished.failed.extend(failures.lock().expect("failures").drain(..));
    if ctx.cancel.load(Ordering::SeqCst) {
        finished.notes.push("Cancelled. Partly downloaded files are kept and resume next time.".into());
    }
    Ok(finished)
}

/// Ample plugins installed without a library download: if the plugin has no
/// working library path yet but the library is on a drive, point it there.
fn link_found_libraries(
    jobs: &[Job],
    vs: &pm_core::settings::VendorSettings,
    names: &[(String, String)],
    plan: &mut plan::Plan,
) {
    let mut extra: Vec<PathBuf> = vs.library_search_dirs.clone();
    extra.extend(vs.library_root.clone());
    let found = library::find_libraries(&library::search_roots(&extra), names);
    for job in jobs.iter().filter(|j| j.plugin_pkg.is_some() && j.library_zip.is_none()) {
        let plist = ample::inst_plist_path(&job.code);
        if library::read_inst_plist(&plist).inst_dir_exists {
            continue;
        }
        if let Some(dir) = found.get(&job.code).and_then(|v| v.first()) {
            plan.steps.push(batch::Step {
                label: format!("{}: link library at {}", job.name, dir.display()),
                product: job.code.clone(),
                op: batch::Op::SetInstDir { plist, dir: dir.clone() },
            });
        }
    }
}

/// Run steps as root after one password prompt. Returns success per step.
/// "label (what the command said)", keeping only the last line of output.
pub(crate) fn with_output(label: &str, out: Option<&String>) -> String {
    match out.and_then(|o| o.lines().rev().find(|l| !l.trim().is_empty())) {
        Some(line) => format!("{label} ({})", line.trim()),
        None => label.to_string(),
    }
}

pub(crate) type StepOutputs = std::collections::BTreeMap<usize, String>;

pub(crate) async fn run_batch(
    app: &AppHandle,
    steps: &[batch::Step],
    work: &std::path::Path,
) -> Result<(Vec<Option<bool>>, StepOutputs), String> {
    let mut step_ok: Vec<Option<bool>> = vec![None; steps.len()];
    if steps.is_empty() {
        return Ok((step_ok, StepOutputs::new()));
    }
    let ctx = app.state::<AppCtx>();
    let log = work.join("batch.log");
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    std::fs::write(&log, b"").map_err(|e| e.to_string())?;
    let script = batch::render_script(steps, &log).map_err(|e| e.to_string())?;

    phase(app, "waiting_password", "Enter your Mac password to continue");
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let tail = spawn_log_tail(app.clone(), log.clone(), steps.to_vec(), done.clone());
    let work_c = work.to_path_buf();
    let result = tauri::async_runtime::spawn_blocking(move || batch::run_privileged(&script, &work_c))
        .await
        .map_err(|e| e.to_string())?;
    done.store(true, Ordering::SeqCst);
    let _ = tail.await;
    result.map_err(|e| e.to_string())?;

    let text = std::fs::read_to_string(&log).unwrap_or_default();
    for ev in text.lines().filter_map(batch::parse_log_line) {
        match ev {
            LogEvent::Ok { step } if step < step_ok.len() => step_ok[step] = Some(true),
            LogEvent::Fail { step, .. } if step < step_ok.len() => step_ok[step] = Some(false),
            _ => {}
        }
    }
    let _ = std::fs::copy(&log, ctx.paths.work.join("last-install.log"));
    Ok((step_ok, batch::step_outputs(&text)))
}

fn needs_follow_up_for(f: &[FollowUp], code: &str) -> bool {
    f.iter().any(|x| match x {
        FollowUp::OpenLibraryInstaller { code: c, .. } => c == code,
    })
}

/// Read the batch log while the script runs and turn lines into UI events.
fn spawn_log_tail(
    app: AppHandle,
    log: PathBuf,
    steps: Vec<batch::Step>,
    done: Arc<std::sync::atomic::AtomicBool>,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let mut seen = 0usize;
        let mut announced = false;
        loop {
            let finished = done.load(Ordering::SeqCst);
            let text = tokio::fs::read_to_string(&log).await.unwrap_or_default();
            let events: Vec<LogEvent> = text.lines().filter_map(batch::parse_log_line).collect();
            if !announced && !events.is_empty() {
                announced = true;
                phase(&app, "installing", format!("{} step(s)", steps.len()));
            }
            for ev in events.iter().skip(seen) {
                let (index, state) = match ev {
                    LogEvent::Begin { step } => (*step, "running"),
                    LogEvent::Ok { step } => (*step, "ok"),
                    LogEvent::Fail { step, .. } => (*step, "failed"),
                    LogEvent::Done { .. } => continue,
                };
                if let Some(s) = steps.get(index) {
                    let _ = app.emit(
                        "install-step",
                        StepEvent { index, total: steps.len(), label: s.label.clone(), product: s.product.clone(), state },
                    );
                }
            }
            seen = events.len();
            if finished {
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    })
}
