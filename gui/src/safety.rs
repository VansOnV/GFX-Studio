//! Backups on every save, autosave, and getting work back after a crash.
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many backups of one file are kept.
const KEEP: usize = 20;

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok()?.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    base.join("GFXStudio")
}

pub fn backups_dir() -> PathBuf {
    dir().join("backups")
}

fn recovery_dir() -> PathBuf {
    dir().join("recovery")
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `20261217-084512` in UTC, from seconds since 1970.
pub fn stamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Civil date from the day count (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}-{:02}{:02}{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

fn key(path: &Path) -> String {
    // FNV-1a: stable between runs, unlike the standard hasher.
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in path.to_string_lossy().to_lowercase().bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Copies the file as it is now into the backups folder, before it is overwritten.
pub fn backup(path: &Path) {
    let Ok(meta) = fs::metadata(path) else { return };
    if !meta.is_file() {
        return;
    }
    let name = path.file_stem().map_or_else(|| "movie".into(), |s| s.to_string_lossy().into_owned());
    let ext = path.extension().map_or_else(|| "gfx".into(), |s| s.to_string_lossy().into_owned());
    let folder = backups_dir().join(format!("{name}-{}", &key(path)[..6]));
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let _ = fs::copy(path, folder.join(format!("{name}_{}.{ext}", stamp(now()))));
    // Keep only the newest few.
    if let Ok(read) = fs::read_dir(&folder) {
        let mut files: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        while files.len() > KEEP {
            let _ = fs::remove_file(files.remove(0));
        }
    }
}

pub struct Recovered {
    pub original: PathBuf,
    pub file: PathBuf,
    pub saved: u64,
}

pub fn write_recovery(original: &Path, data: &[u8]) {
    let folder = recovery_dir();
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let k = key(original);
    if fs::write(folder.join(format!("{k}.tmp")), data).is_ok() && fs::rename(folder.join(format!("{k}.tmp")), folder.join(format!("{k}.gfx"))).is_ok() {
        let _ = fs::write(folder.join(format!("{k}.txt")), format!("{}\n{}\n", original.display(), now()));
    }
}

pub fn clear_recovery(original: &Path) {
    let k = key(original);
    let _ = fs::remove_file(recovery_dir().join(format!("{k}.gfx")));
    let _ = fs::remove_file(recovery_dir().join(format!("{k}.txt")));
}

pub fn clear_all_recovery() {
    let _ = fs::remove_dir_all(recovery_dir());
}

pub fn recovered() -> Vec<Recovered> {
    let Ok(read) = fs::read_dir(recovery_dir()) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "txt") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let mut lines = text.lines();
        let (Some(original), saved) = (lines.next(), lines.next().and_then(|l| l.parse().ok()).unwrap_or(0)) else { continue };
        let file = path.with_extension("gfx");
        if file.exists() {
            out.push(Recovered { original: PathBuf::from(original), file, saved });
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.saved));
    out
}

pub fn write_session(files: &[PathBuf]) {
    let _ = fs::create_dir_all(dir());
    let text: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    let _ = fs::write(dir().join("session.txt"), text.join("\n"));
}

pub fn read_session() -> Vec<PathBuf> {
    fs::read_to_string(dir().join("session.txt")).map(|t| t.lines().filter(|l| !l.is_empty()).map(PathBuf::from).filter(|p| p.exists()).collect()).unwrap_or_default()
}

/// Holds a lock for as long as the program runs, so a second window is not mistaken for a crash.
pub struct Run {
    file: Option<File>,
    /// The last run did not end cleanly.
    pub crashed: bool,
}

impl Run {
    pub fn start() -> Run {
        let _ = fs::create_dir_all(dir());
        let path = dir().join("running.lock");
        let Ok(file) = fs::OpenOptions::new().create(true).read(true).write(true).truncate(false).open(&path) else { return Run { file: None, crashed: false } };
        if file.try_lock().is_err() {
            // Another window is open: leave recovery to it.
            return Run { file: None, crashed: false };
        }
        let crashed = file.metadata().is_ok_and(|m| m.len() > 0);
        let _ = std::io::Write::write_all(&mut &file, b"running");
        Run { file: Some(file), crashed }
    }

    /// Called on a clean exit.
    pub fn finish(&mut self) {
        if let Some(f) = self.file.take() {
            let _ = f.set_len(0);
        }
    }
}

pub fn recent() -> Vec<PathBuf> {
    fs::read_to_string(dir().join("recent.txt")).map(|t| t.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect()).unwrap_or_default()
}

pub fn add_recent(path: &Path) {
    let mut list = recent();
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(10);
    let _ = fs::create_dir_all(dir());
    let text: Vec<String> = list.iter().map(|f| f.display().to_string()).collect();
    let _ = fs::write(dir().join("recent.txt"), text.join("\n"));
}

pub fn open_folder(path: &Path) {
    let _ = fs::create_dir_all(path);
    #[cfg(windows)]
    let tool = "explorer";
    #[cfg(not(windows))]
    let tool = "xdg-open";
    let _ = std::process::Command::new(tool).arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backups_are_kept_and_pruned_and_recovery_round_trips() {
        let tmp = std::env::temp_dir().join(format!("gfxsafe{}", now()));
        std::fs::create_dir_all(&tmp).unwrap();
        // SAFETY: single test touching the environment.
        unsafe { std::env::set_var("APPDATA", &tmp) };
        let f = tmp.join("a.gfx");
        std::fs::write(&f, b"one").unwrap();
        backup(&f);
        let folder = std::fs::read_dir(backups_dir()).unwrap().next().unwrap().unwrap().path();
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        for i in 0..30 {
            std::fs::write(folder.join(format!("a_2020{i:04}-000000.gfx")), b"x").unwrap();
        }
        backup(&f);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), KEEP);
        write_recovery(&f, b"data");
        let r = recovered();
        assert_eq!(r.len(), 1);
        assert_eq!(std::fs::read(&r[0].file).unwrap(), b"data");
        clear_recovery(&f);
        assert!(recovered().is_empty());
        assert_eq!(stamp(1797500000), "20261217-093320");
        let mut a = Run::start();
        assert!(!a.crashed);
        let b = Run::start();
        assert!(b.file.is_none());
        drop(a.file.take()); // a crash: lock released, content left behind
        drop(b);
        let c = Run::start();
        assert!(c.crashed);
    }
}
