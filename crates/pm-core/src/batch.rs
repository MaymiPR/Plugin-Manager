//! An install batch: every privileged step for one "Install" click, written as
//! one shell script and run with a single macOS administrator prompt.
//!
//! Downloads, unzipping and pkg expansion happen before this, as the normal
//! user. Only the steps that write to protected folders end up here.
//!
//! Progress is reported by the script into a log file as lines like
//! `@@STEP 3 BEGIN`, `@@STEP 3 OK`, `@@STEP 3 FAIL 1`, `@@DONE 0`, which the
//! app reads while the script runs.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::IoContext;
use crate::{Error, Format, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Run a vendor package, optionally with format choices applied, onto a
    /// drive (`/` or `/Volumes/<drive>`; default `/`).
    InstallPkg {
        pkg: PathBuf,
        choices: Option<PathBuf>,
        #[serde(default)]
        target: Option<PathBuf>,
    },
    /// Copy a plugin bundle into a folder, replacing an older copy.
    CopyBundle { src: PathBuf, dest_dir: PathBuf, owner: Option<String> },
    /// Remove a plugin bundle the vendor package forced in but the user did not want.
    RemoveBundle { path: PathBuf },
    /// Move an extracted sample library folder (`XXX_Library`) into place,
    /// replacing an older copy of the same library, owned by the user.
    MoveLibrary { src: PathBuf, dest_parent: PathBuf, owner: Option<String> },
    /// Point an Ample product at its library.
    SetInstDir { plist: PathBuf, dir: PathBuf },
    /// Move something to the Trash of the drive it is on (undoable from Finder).
    Trash { path: PathBuf, user: String, home: PathBuf },
    /// Delete something permanently.
    Delete { path: PathBuf },
    /// Forget macOS install records whose id starts with `prefix` (e.g. "com.amplesound.ACX.").
    ForgetReceipts { prefix: String },
}

/// `/` or a drive `/Volumes/<name>`: the only valid `installer -target` values.
pub fn is_install_target(p: &Path) -> bool {
    if p == Path::new("/") {
        return true;
    }
    let parts: Vec<_> = p.components().collect();
    parts.len() == 3 && p.starts_with("/Volumes") && !p.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

/// The drive a path is on, as an `installer -target` value.
pub fn volume_of(p: &Path) -> PathBuf {
    match p.strip_prefix("/Volumes").ok().and_then(|r| r.components().next()) {
        Some(v) => Path::new("/Volumes").join(v),
        None => PathBuf::from("/"),
    }
}

/// A sample library folder name: `ACX_Library`, `ACDD_Library_202609`
/// (newer builds carry a date), or `Ample Guitar M Library`.
pub fn is_library_folder_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n.len() > 8 && n.ends_with(" library") {
        return true;
    }
    match n.find("_library") {
        Some(i) if i > 0 => {
            let rest = &n[i + "_library".len()..];
            rest.is_empty() || (rest.starts_with('_') && rest[1..].chars().all(|c| c.is_ascii_digit()) && rest.len() > 1)
        }
        _ => false,
    }
}

/// What uninstall is allowed to touch: plugin bundles, sample library folders
/// (`XXX_Library`), and a product's own folder inside an Ample/Sonnox app folder.
pub fn is_removable(p: &Path) -> bool {
    if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return false;
    }
    if is_plugin_bundle(p) {
        return true;
    }
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if is_library_folder_name(&name) {
        return p.components().count() >= 3;
    }
    for app_dir in ["/Applications/Ample Sound", "/Applications/Sonnox"] {
        if let Ok(rest) = p.strip_prefix(app_dir) {
            return rest.components().count() == 1 && !name.ends_with(".app");
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Shown in the UI, e.g. "Ample China Xun: plugin 4.1.0".
    pub label: String,
    /// Product this step belongs to (for per-product status).
    pub product: String,
    pub op: Op,
}

pub fn sh_quote(p: impl AsRef<std::ffi::OsStr>) -> String {
    let s = p.as_ref().to_string_lossy();
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn valid_user(u: &str) -> bool {
    !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn is_plugin_bundle(p: &Path) -> bool {
    p.is_absolute()
        && p.extension()
            .and_then(|e| Format::from_extension(&e.to_string_lossy()))
            .is_some()
        && !p.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

pub fn render_op(op: &Op) -> Result<String> {
    let q = sh_quote;
    Ok(match op {
        Op::InstallPkg { pkg, choices, target } => {
            let mut cmd = format!("/usr/sbin/installer -pkg {}", q(pkg));
            if let Some(c) = choices {
                cmd.push_str(&format!(" -applyChoiceChangesXML {}", q(c)));
            }
            match target {
                None => cmd.push_str(" -target /"),
                Some(t) if is_install_target(t) => cmd.push_str(&format!(" -target {}", q(t))),
                Some(t) => return Err(Error::Invalid(format!("not a drive: {}", t.display()))),
            }
            cmd
        }
        Op::CopyBundle { src, dest_dir, owner } => {
            let name = src
                .file_name()
                .ok_or_else(|| Error::Invalid(format!("bad bundle path {}", src.display())))?;
            let dest = dest_dir.join(name);
            if !is_plugin_bundle(&dest) {
                return Err(Error::Invalid(format!("refusing to write {}", dest.display())));
            }
            let mut cmd = format!(
                "/bin/mkdir -p {d} && /bin/rm -rf {t} && /usr/bin/ditto {s} {t} && /bin/chmod -R 755 {t}",
                d = q(dest_dir),
                t = q(&dest),
                s = q(src)
            );
            if let Some(u) = owner.as_deref().filter(|u| valid_user(u)) {
                cmd.push_str(&format!(
                    " && /usr/sbin/chown {u}:staff {} && /usr/sbin/chown -R {u}:staff {}",
                    q(dest_dir),
                    q(&dest)
                ));
            }
            cmd
        }
        Op::RemoveBundle { path } => {
            if !is_plugin_bundle(path) {
                return Err(Error::Invalid(format!("refusing to remove {}", path.display())));
            }
            format!("/bin/rm -rf {}", q(path))
        }
        Op::MoveLibrary { src, dest_parent, owner } => {
            crate::library::validate_library_path(dest_parent)?;
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|n| is_library_folder_name(n))
                .ok_or_else(|| Error::Invalid(format!("not a library folder: {}", src.display())))?;
            let dest = dest_parent.join(name);
            let mut cmd = format!(
                "/bin/mkdir -p {p} && /bin/rm -rf {d} && /bin/mv {s} {d}",
                p = q(dest_parent),
                s = q(src),
                d = q(&dest)
            );
            if let Some(u) = owner.as_deref().filter(|u| valid_user(u)) {
                cmd.push_str(&format!(" && /usr/sbin/chown -R {u}:staff {}", q(&dest)));
            }
            cmd
        }
        Op::Trash { path, user, home } => {
            if !is_removable(path) || !valid_user(user) {
                return Err(Error::Invalid(format!("refusing to remove {}", path.display())));
            }
            format!("trash_item {} {} {}", q(path), sh_quote(user), q(home))
        }
        Op::Delete { path } => {
            if !is_removable(path) {
                return Err(Error::Invalid(format!("refusing to delete {}", path.display())));
            }
            format!("/bin/rm -rf {}", q(path))
        }
        Op::ForgetReceipts { prefix } => {
            if prefix.is_empty() || !prefix.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
                return Err(Error::Invalid(format!("bad receipt prefix {prefix}")));
            }
            let pat = prefix.replace('.', "\\.");
            format!(
                "/usr/sbin/pkgutil --pkgs | /usr/bin/grep -i '^{pat}' | while read -r id; do /usr/sbin/pkgutil --forget \"$id\" >/dev/null; done; true"
            )
        }
        Op::SetInstDir { plist, dir } => {
            crate::library::validate_library_path(dir)?;
            format!(
                "/usr/bin/plutil -replace InstDir -string {} {}",
                q(dir),
                q(plist)
            )
        }
    })
}

/// Moves $1 to the Trash of its drive, as Finder does: ~/.Trash on the
/// startup disk, /Volumes/<drive>/.Trashes/<uid> elsewhere. Never overwrites
/// something already in the Trash.
pub const TRASH_FN: &str = r#"
trash_item() {
  src="$1"; user="$2"; home="$3"
  [ -e "$src" ] || return 0
  case "$src" in
    /Volumes/*) vol=$(printf '%s' "$src" | /usr/bin/cut -d/ -f1-3); uid=$(/usr/bin/id -u "$user"); dir="$vol/.Trashes/$uid" ;;
    *) dir="$home/.Trash" ;;
  esac
  if [ ! -d "$dir" ]; then /bin/mkdir -p "$dir" && /usr/sbin/chown "$user" "$dir" && /bin/chmod 700 "$dir"; fi
  base=$(/usr/bin/basename "$src"); dest="$dir/$base"
  [ -e "$dest" ] && dest="$dir/$base $(/bin/date +%Y-%m-%d\ %H.%M.%S)"
  /bin/mv "$src" "$dest" && /usr/sbin/chown -R "$user" "$dest"
}
"#;

/// The full script. Every step runs even if an earlier one fails, so one bad
/// download does not block the rest; failures are reported per step.
pub fn render_script(steps: &[Step], log: &Path) -> Result<String> {
    let mut s = String::from(
        "#!/bin/sh\n# Generated by Plugin Manager. Runs as root after one password prompt.\n",
    );
    s.push_str(&format!("LOG={}\n", sh_quote(log)));
    s.push_str(
        "FAILED=0\n\
         step() { printf '@@STEP %s %s\\n' \"$1\" \"$2\" >> \"$LOG\"; }\n",
    );
    s.push_str(TRASH_FN);
    for (i, st) in steps.iter().enumerate() {
        // A step that fails the safety checks fails on its own (with the
        // reason in the log) instead of stopping the whole batch.
        let cmd = match render_op(&st.op) {
            Ok(c) => c,
            Err(e) => format!("echo {} >&2; false", sh_quote(e.to_string())),
        };
        s.push_str(&format!(
            "\n# {label}\nstep {i} BEGIN\n{{ {cmd}; }} >> \"$LOG\" 2>&1\nrc=$?\nif [ $rc -eq 0 ]; then step {i} OK; else step {i} \"FAIL $rc\"; FAILED=1; fi\n",
            label = st.label.replace('\n', " ")
        ));
    }
    s.push_str("\nprintf '@@DONE %s\\n' \"$FAILED\" >> \"$LOG\"\nexit 0\n");
    Ok(s)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum LogEvent {
    Begin { step: usize },
    Ok { step: usize },
    Fail { step: usize, code: i32 },
    Done { failed: bool },
}

/// The output each step printed, by step number (what `rm`, `installer` etc. said).
pub fn step_outputs(log: &str) -> std::collections::BTreeMap<usize, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut current: Option<usize> = None;
    let mut buf = String::new();
    for line in log.lines() {
        match parse_log_line(line) {
            Some(LogEvent::Begin { step }) => {
                current = Some(step);
                buf.clear();
            }
            Some(LogEvent::Ok { step } | LogEvent::Fail { step, .. }) => {
                if current == Some(step) && !buf.trim().is_empty() {
                    out.insert(step, buf.trim().to_string());
                }
                current = None;
            }
            Some(LogEvent::Done { .. }) => {}
            None => {
                if current.is_some() {
                    buf.push_str(line);
                    buf.push('\n');
                }
            }
        }
    }
    out
}

pub fn parse_log_line(line: &str) -> Option<LogEvent> {
    let mut it = line.split_whitespace();
    match it.next()? {
        "@@STEP" => {
            let step = it.next()?.parse().ok()?;
            match it.next()? {
                "BEGIN" => Some(LogEvent::Begin { step }),
                "OK" => Some(LogEvent::Ok { step }),
                "FAIL" => Some(LogEvent::Fail {
                    step,
                    code: it.next().and_then(|c| c.parse().ok()).unwrap_or(1),
                }),
                _ => None,
            }
        }
        "@@DONE" => Some(LogEvent::Done {
            failed: it.next() != Some("0"),
        }),
        _ => None,
    }
}

/// Write the script privately and run it through the standard macOS
/// administrator prompt. Blocks until the script finishes.
pub fn run_privileged(script: &str, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).at(dir)?;
    let path = dir.join("install-batch.sh");
    std::fs::write(&path, script).at(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).at(&path)?;
    }
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "do shell script \"/bin/sh \" & quoted form of (item 1 of argv) with prompt \"Plugin Manager needs your password to install plugins.\" with administrator privileges",
            "-e",
            "end run",
        ])
        .arg(&path)
        .output()
        .at("/usr/bin/osascript")?;
    let _ = std::fs::remove_file(&path);
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    if err.contains("-128") {
        return Err(Error::Invalid("Installation cancelled (password prompt closed).".into()));
    }
    Err(Error::Command {
        cmd: "osascript (administrator)".into(),
        detail: err.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_safely() {
        assert_eq!(sh_quote("/a b/it's"), r"'/a b/it'\''s'");
    }

    #[test]
    fn renders_and_parses() {
        let steps = vec![
            Step {
                label: "ACX plugin".into(),
                product: "ACX".into(),
                op: Op::InstallPkg {
                    pkg: "/tmp/dl/ACX.pkg".into(),
                    choices: Some("/tmp/dl/ACX.choices.xml".into()),
                    target: None,
                },
            },
            Step {
                label: "remove forced VST3".into(),
                product: "ACX".into(),
                op: Op::RemoveBundle { path: "/Library/Audio/Plug-Ins/VST3/ACX.vst3".into() },
            },
            Step {
                label: "library path".into(),
                product: "ACX".into(),
                op: Op::SetInstDir {
                    plist: "/Applications/Ample Sound/ACX/Configs/com.amplesound.ACX.inst.plist".into(),
                    dir: "/Volumes/Samples/Ample/ACX_Library".into(),
                },
            },
        ];
        let s = render_script(&steps, Path::new("/tmp/log file.txt")).unwrap();
        assert!(s.contains("-applyChoiceChangesXML '/tmp/dl/ACX.choices.xml' -target /"));
        assert!(s.contains("LOG='/tmp/log file.txt'"));
        assert!(s.contains("plutil -replace InstDir -string '/Volumes/Samples/Ample/ACX_Library'"));
        assert!(s.contains("step 2 BEGIN"));

        assert_eq!(parse_log_line("@@STEP 2 FAIL 1"), Some(LogEvent::Fail { step: 2, code: 1 }));
        assert_eq!(parse_log_line("@@STEP 0 OK"), Some(LogEvent::Ok { step: 0 }));
        assert_eq!(parse_log_line("@@DONE 0"), Some(LogEvent::Done { failed: false }));
        assert_eq!(parse_log_line("installer: success"), None);
        let outs = step_outputs("@@STEP 0 BEGIN\n@@STEP 0 OK\n@@STEP 1 BEGIN\nrm: /Volumes/X/A_Library: Operation not permitted\n@@STEP 1 FAIL 1\n@@DONE 1\n");
        assert_eq!(outs.get(&1).map(String::as_str), Some("rm: /Volumes/X/A_Library: Operation not permitted"));
        assert!(!outs.contains_key(&0));
    }

    #[test]
    fn install_targets() {
        assert!(is_install_target(Path::new("/")));
        assert!(is_install_target(Path::new("/Volumes/Sample Drive")));
        assert!(!is_install_target(Path::new("/Volumes")));
        assert!(!is_install_target(Path::new("/Volumes/Sample Drive/Ample")));
        assert!(!is_install_target(Path::new("/Users/me")));
        assert_eq!(volume_of(Path::new("/Volumes/Sample Drive/Ample Libs")), PathBuf::from("/Volumes/Sample Drive"));
        assert_eq!(volume_of(Path::new("/Users/Shared/Ample")), PathBuf::from("/"));
        let op = Op::InstallPkg { pkg: "/w/AGM_Library_Installer.pkg".into(), choices: None, target: Some("/Volumes/Sample Drive".into()) };
        assert!(render_op(&op).unwrap().ends_with("-target '/Volumes/Sample Drive'"));
        let bad = Op::InstallPkg { pkg: "/w/x.pkg".into(), choices: None, target: Some("/Users".into()) };
        assert!(render_op(&bad).is_err());
    }

    #[test]
    fn library_folder_names() {
        assert!(is_library_folder_name("ACX_Library"));
        assert!(is_library_folder_name("ACDD_Library_202609"));
        assert!(is_library_folder_name("Ample Guitar M Library"));
        assert!(!is_library_folder_name("Library"));
        assert!(!is_library_folder_name("ACX_Library_old"));
        assert!(!is_library_folder_name("_Library"));
    }

    #[test]
    fn one_refused_step_does_not_stop_the_batch() {
        let steps = vec![
            Step { label: "bad".into(), product: "X".into(), op: Op::Delete { path: "/Volumes/Samples".into() } },
            Step { label: "ok".into(), product: "X".into(), op: Op::ForgetReceipts { prefix: "com.amplesound.X.".into() } },
        ];
        let s = render_script(&steps, Path::new("/tmp/log")).unwrap();
        assert!(s.contains("refusing to delete /Volumes/Samples"));
        assert!(s.contains("step 1 BEGIN"));
    }

    #[test]
    fn removable_paths() {
        assert!(is_removable(Path::new("/Library/Audio/Plug-Ins/VST3/ACX.vst3")));
        assert!(is_removable(Path::new("/Volumes/Samples/Ample/ACX_Library")));
        assert!(is_removable(Path::new("/Volumes/Sample Drive/Applications/Ample Sound/ACDD/ACDD_Library_202609")));
        assert!(is_removable(Path::new("/Applications/Ample Sound/ACX")));
        assert!(!is_removable(Path::new("/Applications/Ample Sound")));
        assert!(!is_removable(Path::new("/Applications/Ample Sound/ActivationManager3.app")));
        assert!(!is_removable(Path::new("/Applications/Ample Sound/ACX/Configs")));
        assert!(!is_removable(Path::new("/Volumes/Samples")));
        assert!(!is_removable(Path::new("/Users/me")));
        assert!(!is_removable(Path::new("/Library")));
        assert!(!is_removable(Path::new("/x_Library")));
    }

    #[cfg(unix)]
    #[test]
    fn trash_moves_into_trash_folder() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        // Run only the trash function against a plain folder layout.
        let src = t.path().join("Lib/ACX_Library");
        std::fs::create_dir_all(src.join("Samples")).unwrap();
        let user = std::env::var("USER").unwrap_or_else(|_| "root".into());
        // macOS tool paths -> plain names, so the same logic runs on any Unix.
        let func = TRASH_FN.replace("/usr/sbin/", "").replace("/usr/bin/", "").replace("/bin/", "");
        let script = format!("{func}\ntrash_item '{}' '{user}' '{}'", src.display(), home.display());
        let ok = Command::new("/bin/sh").arg("-c").arg(&script).status().unwrap();
        assert!(ok.success());
        assert!(!src.exists());
        assert!(home.join(".Trash/ACX_Library/Samples").exists());
        // A second item with the same name does not overwrite the first.
        std::fs::create_dir_all(&src).unwrap();
        Command::new("/bin/sh").arg("-c").arg(&script).status().unwrap();
        let n = std::fs::read_dir(home.join(".Trash")).unwrap().count();
        assert_eq!(n, 2);
    }

    #[test]
    fn refuses_dangerous_paths() {
        let bad = Op::RemoveBundle { path: "/Library".into() };
        assert!(render_op(&bad).is_err());
        let bad = Op::RemoveBundle { path: "/Library/Audio/../x.vst3".into() };
        assert!(render_op(&bad).is_err());
        let bad = Op::Delete { path: "/Volumes/Samples".into() };
        assert!(render_op(&bad).is_err());
        let bad = Op::ForgetReceipts { prefix: "com.x; rm -rf /".into() };
        assert!(render_op(&bad).is_err());
        let ok = Op::ForgetReceipts { prefix: "com.amplesound.ACX.".into() };
        assert!(render_op(&ok).unwrap().contains("'^com\\.amplesound\\.ACX\\.'"));
    }

    #[cfg(unix)]
    #[test]
    fn script_runs_in_sh() {
        // Execute a rendered script with harmless steps to prove the shell syntax is valid.
        let t = tempfile::tempdir().unwrap();
        let log = t.path().join("log.txt");
        let src = t.path().join("src/ACX.vst3");
        std::fs::create_dir_all(&src).unwrap();
        let steps = vec![Step {
            label: "copy".into(),
            product: "ACX".into(),
            op: Op::RemoveBundle { path: t.path().join("gone.vst3") },
        }];
        let script = render_script(&steps, &log).unwrap();
        let status = Command::new("/bin/sh").arg("-c").arg(&script).status().unwrap();
        assert!(status.success());
        let text = std::fs::read_to_string(&log).unwrap();
        let events: Vec<_> = text.lines().filter_map(parse_log_line).collect();
        assert_eq!(
            events,
            vec![LogEvent::Begin { step: 0 }, LogEvent::Ok { step: 0 }, LogEvent::Done { failed: false }]
        );
    }
}
