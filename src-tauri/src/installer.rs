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
struct Remote {
    part: &'static str,
    url: String,
    file_name: String,
}

#[derive(Debug, Clone)]
struct Item {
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

async fn run(app: &AppHandle, req: InstallRequest) -> Result<Finished, String> {
    let ctx = app.state::<AppCtx>();
    let settings = ctx.settings();
    let vs = settings.vendor(&req.vendor);
    if vs.formats.is_empty() && req.plugins {
        return Err("Choose at least one plugin format in Settings.".into());
    }
    let items = items_for(app, &req)?;
    let mut finished = Finished { vendor: req.vendor.clone(), ..Default::default() };

    // 1. Downloads, a few at a time.
    phase(app, "downloading", format!("{} product(s)", items.len()));
    let client = download::client();
    // Sonnox downloads go through one browser window, one at a time.
    let permits = if req.vendor == SONNOX { 1 } else { settings.max_parallel_downloads.max(1) };
    let sem = Arc::new(Semaphore::new(permits));
    let jobs: Arc<Mutex<BTreeMap<String, Job>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let failures: Arc<Mutex<Vec<Failure>>> = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    let dl_dir = settings.download_dir.join(&req.vendor);

    for it in &items {
        jobs.lock().expect("jobs").insert(
            it.code.clone(),
            Job {
                vendor: req.vendor.clone(),
                code: it.code.clone(),
                name: it.name.clone(),
                plugin_pkg: None,
                dsp_pkg: None,
                library_zip: None,
            },
        );
        if let Some(local) = req.local_files.get(&it.code) {
            jobs.lock().expect("jobs").get_mut(&it.code).expect("job exists").plugin_pkg = Some(local.clone());
            continue;
        }
        for r in it.remotes.clone() {
            let app = app.clone();
            let client = client.clone();
            let sem = sem.clone();
            let jobs = jobs.clone();
            let failures = failures.clone();
            let cancel = ctx.cancel.clone();
            let code = it.code.clone();
            let vendor = req.vendor.clone();
            let dest = dl_dir.join(&r.file_name);
            handles.push(tauri::async_runtime::spawn(async move {
                let _permit = sem.acquire().await.expect("semaphore open");
                let emit = |state: &str, prog: Progress, message: Option<String>| {
                    let _ = app.emit(
                        "install-download",
                        DownloadEvent {
                            vendor: &vendor,
                            code: &code,
                            part: r.part,
                            downloaded: prog.downloaded,
                            total: prog.total,
                            state,
                            message,
                        },
                    );
                };
                let zero = Progress { downloaded: 0, total: None };
                emit("starting", zero, None);
                let result = if vendor == SONNOX {
                    emit("downloading", zero, None);
                    crate::sonnox_web::download(&app, &r.url, &dest).await
                } else {
                    download::download(&client, &r.url, &dest, cancel, |prog| emit("downloading", prog, None))
                        .await
                        .map_err(|e| e.to_string())
                };
                match result {
                    Ok(path) => {
                        emit("done", zero, None);
                        let mut j = jobs.lock().expect("jobs");
                        let job = j.get_mut(&code).expect("job exists");
                        match r.part {
                            "plugin" => job.plugin_pkg = Some(path),
                            "dsp" => job.dsp_pkg = Some(path),
                            _ => job.library_zip = Some(path),
                        }
                    }
                    Err(e) => {
                        emit("failed", zero, Some(e.to_string()));
                        failures.lock().expect("failures").push(Failure {
                            code: code.clone(),
                            reason: format!("{} download failed: {e}", r.part),
                        });
                    }
                }
            }));
        }
    }
    for h in handles {
        let _ = h.await;
    }
    finished.failed.extend(failures.lock().expect("failures").drain(..));
    if ctx.cancel.load(Ordering::SeqCst) {
        return Err("Cancelled. Partial downloads are kept and will resume next time.".into());
    }

    let jobs: Vec<Job> = jobs
        .lock()
        .expect("jobs")
        .values()
        .filter(|j| j.plugin_pkg.is_some() || j.dsp_pkg.is_some() || j.library_zip.is_some())
        .cloned()
        .collect();
    if jobs.is_empty() {
        return Ok(finished);
    }

    // 2. Prepare as the normal user (unzip, read package contents).
    phase(app, "preparing", "Unpacking and checking installers");
    let work = ctx.paths.work.join(chrono::Local::now().format("batch-%Y%m%d-%H%M%S").to_string());
    let (vs_c, jobs_c, work_c) = (vs.clone(), jobs.clone(), work.clone());
    let names: Vec<(String, String)> = items.iter().map(|i| (i.code.clone(), i.name.clone())).collect();
    let plan = tauri::async_runtime::spawn_blocking(move || {
        let pre_existing: BTreeSet<PathBuf> = Format::ALL
            .iter()
            .flat_map(|f| scan::scan_dir(*f, &f.system_dir(), 2))
            .map(|b| b.path)
            .collect();
        let mut plan = plan::plan_batch(&jobs_c, &vs_c, &pre_existing, &work_c);
        if jobs_c.iter().any(|j| j.vendor == AMPLE) {
            link_found_libraries(&jobs_c, &vs_c, &names, &mut plan);
        }
        plan
    })
    .await
    .map_err(|e| e.to_string())?;
    finished.notes.extend(plan.notes.iter().cloned());

    // 3. One password prompt, every privileged step.
    let (step_ok, outputs) = run_batch(app, &plan.steps, &work).await?;

    // 4. Record results per product.
    let item_by_code: BTreeMap<&str, &Item> = items.iter().map(|i| (i.code.as_str(), i)).collect();
    for job in &jobs {
        let mine: Vec<(usize, &batch::Step)> =
            plan.steps.iter().enumerate().filter(|(_, s)| s.product == job.code).collect();
        let needs_follow_up = needs_follow_up_for(&plan.follow_ups, &job.code);
        let all_ok = !mine.is_empty() && mine.iter().all(|(i, _)| step_ok[*i] == Some(true));
        if all_ok || (mine.is_empty() && needs_follow_up) {
            finished.succeeded.push(job.code.clone());
            if job.vendor == AMPLE {
                let it = item_by_code[job.code.as_str()];
                let plugin_ok = job.plugin_pkg.is_some();
                let lib_ok = job.library_zip.is_some() && !needs_follow_up;
                ctx.update_state(|s| {
                    let rec = s.ample_installed.entry(job.code.clone()).or_default();
                    if plugin_ok {
                        rec.plugin_version = it.plugin_version.clone();
                    }
                    if lib_ok {
                        rec.library_file = it.library_file.clone();
                    }
                    rec.installed_at = Some(now());
                })?;
            }
            if settings.delete_after_install {
                for f in [&job.plugin_pkg, &job.dsp_pkg, &job.library_zip].into_iter().flatten() {
                    let _ = std::fs::remove_file(f);
                }
            }
        } else {
            let failed: Vec<String> = mine
                .iter()
                .filter(|(i, _)| step_ok[*i] != Some(true))
                .map(|(i, s)| with_output(&s.label, outputs.get(i)))
                .collect();
            let reason = if !failed.is_empty() {
                format!("failed: {}", failed.join("; "))
            } else {
                plan.notes
                    .iter()
                    .find(|n| n.starts_with(&format!("{}:", job.name)))
                    .cloned()
                    .unwrap_or_else(|| "nothing could be prepared".into())
            };
            finished.failed.push(Failure { code: job.code.clone(), reason });
        }
    }

    // 5. Library installers that need you to click through.
    for f in &plan.follow_ups {
        let FollowUp::OpenLibraryInstaller { code, app: installer, library_dir } = f;
        let _ = std::process::Command::new("/usr/bin/open").arg(installer).spawn();
        finished.follow_ups.push(format!(
            "{code}: the library installer opened. Choose {} as the location when it asks.",
            library_dir.display()
        ));
    }

    // Clean the scratch folder and unzip staging.
    let _ = std::fs::remove_dir_all(&work);
    for job in jobs.iter().filter(|j| j.library_zip.is_some()) {
        if needs_follow_up_for(&plan.follow_ups, &job.code) {
            continue; // the library installer app is still running from there
        }
        let staging_parent = plan::library_root(&vs, &job.code).join(plan::STAGING_DIR);
        let _ = std::fs::remove_dir_all(staging_parent.join(&job.code));
        let _ = std::fs::remove_dir(&staging_parent); // only if now empty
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
