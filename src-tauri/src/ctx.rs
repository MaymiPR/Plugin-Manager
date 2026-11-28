use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use pm_core::settings::Settings;
use pm_core::state::AppState;

pub struct Paths {
    pub settings: PathBuf,
    pub state: PathBuf,
    /// Scratch space: choice files, expanded packages, batch logs.
    pub work: PathBuf,
}

pub struct AppCtx {
    pub paths: Paths,
    pub settings: Mutex<Settings>,
    pub state: Mutex<AppState>,
    pub busy: AtomicBool,
    pub cancel: Arc<AtomicBool>,
    pub sonnox_web: crate::sonnox_web::WebDownloads,
}

impl AppCtx {
    pub fn new(data_dir: PathBuf) -> AppCtx {
        let paths = Paths {
            settings: data_dir.join("settings.json"),
            state: data_dir.join("state.json"),
            work: data_dir.join("work"),
        };
        AppCtx {
            settings: Mutex::new(Settings::load(&paths.settings)),
            state: Mutex::new(AppState::load(&paths.state)),
            paths,
            busy: AtomicBool::new(false),
            cancel: Arc::new(AtomicBool::new(false)),
            sonnox_web: Default::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().expect("settings lock").clone()
    }

    pub fn update_state(&self, f: impl FnOnce(&mut AppState)) -> Result<(), String> {
        let mut s = self.state.lock().expect("state lock");
        f(&mut s);
        s.save(&self.paths.state).map_err(|e| e.to_string())
    }
}

pub fn now() -> String {
    chrono::Local::now().to_rfc3339()
}
