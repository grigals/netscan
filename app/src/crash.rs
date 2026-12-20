//! Crash reports. They stay on this computer, in limited number, size and age.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const KEEP: usize = 5;
const MAX_BYTES: usize = 64 * 1024;
const MAX_DAYS: u64 = 30;
const MAX_AGE: Duration = Duration::from_secs(MAX_DAYS * 86_400);

/// What the About page says about how long reports are kept.
pub fn limits() -> String {
    format!("They stay on this PC; at most {KEEP}, for {MAX_DAYS} days")
}

pub fn folder() -> Option<PathBuf> {
    Some(crate::store::dir()?.join("crashes"))
}

/// From now on a crash leaves a report.
pub fn install() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = folder() {
            let thread = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_owned();
            let trace = std::backtrace::Backtrace::force_capture();
            let text = format!(
                "NetScan {}\nthread {thread}\n{info}\n\n{trace}\n",
                env!("CARGO_PKG_VERSION")
            );
            let _ = write(&dir, &text);
        }
        before(info);
    }));
    if let Some(dir) = folder() {
        clean_up(&dir);
    }
}

fn write(dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // Cut on a letter, not inside one.
    let end = (0..=text.len().min(MAX_BYTES))
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0);
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    std::fs::write(dir.join(format!("crash-{time}.txt")), &text[..end])?;
    clean_up(dir);
    Ok(())
}

pub fn reports(dir: &Path) -> Vec<(SystemTime, PathBuf)> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut list: Vec<_> = files
        .filter(|f| f.file_name().to_string_lossy().starts_with("crash-"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    list.sort();
    list
}

/// Removes what is too old or too much.
fn clean_up(dir: &Path) {
    let list = reports(dir);
    let too_many = list.len().saturating_sub(KEEP);
    for (i, (time, file)) in list.iter().enumerate() {
        if i < too_many || time.elapsed().is_ok_and(|age| age > MAX_AGE) {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_reports_are_limited_in_number_and_size() {
        let dir = std::env::temp_dir().join(format!("netscan-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for _ in 0..KEEP + 3 {
            write(&dir, &"\u{e4}".repeat(MAX_BYTES)).unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
        let list = reports(&dir);
        assert_eq!(list.len(), KEEP);
        assert!(
            list.iter()
                .all(|(_, f)| std::fs::metadata(f).unwrap().len() <= MAX_BYTES as u64)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
