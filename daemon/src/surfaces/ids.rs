use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
};

pub struct IdMint {
    prefix: &'static str,
    last: Mutex<u64>,
    kept_in: OnceLock<PathBuf>,
}

impl IdMint {
    pub fn seeded<'a>(prefix: &'static str, ids: impl IntoIterator<Item = &'a str>) -> Self {
        let last = ids
            .into_iter()
            .filter_map(Self::trailing_number)
            .max()
            .unwrap_or(0);
        Self {
            prefix,
            last: Mutex::new(last),
            kept_in: OnceLock::new(),
        }
    }

    pub fn keep_in(&self, path: PathBuf) -> Result<(), String> {
        if let Some(directory) = path.parent() {
            crate::config::create_directory(directory)
                .map_err(|error| format!("{}: {error}", directory.display()))?;
        }
        match fs::read_to_string(&path) {
            Ok(text) => {
                let saved = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("{} does not hold a number", path.display()))?;
                self.raise_to(saved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
        Self::write_mark(&path, self.last())?;
        let _ = self.kept_in.set(path);
        Ok(())
    }

    pub fn last(&self) -> u64 {
        *self.lock()
    }

    pub fn mint(&self, is_taken: impl Fn(&str) -> bool) -> Result<String, String> {
        let mut last = self.lock();
        let mut number = *last;
        let id = loop {
            number += 1;
            let id = format!("{}{number}", self.prefix);
            if !is_taken(&id) {
                break id;
            }
        };
        if let Some(path) = self.kept_in.get() {
            Self::write_mark(path, number)?;
        }
        *last = number;
        Ok(id)
    }

    fn raise_to(&self, number: u64) {
        let mut last = self.lock();
        *last = (*last).max(number);
    }

    fn lock(&self) -> MutexGuard<'_, u64> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_mark(path: &Path, number: u64) -> Result<(), String> {
        let temp = path.with_extension("tmp");
        let write = || -> std::io::Result<()> {
            let mut file = fs::File::create(&temp)?;
            file.write_all(number.to_string().as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, path)?;
            path.parent().map_or(Ok(()), Self::sync_directory)
        };
        write().map_err(|error| format!("{}: {error}", path.display()))
    }

    fn sync_directory(directory: &Path) -> std::io::Result<()> {
        fs::File::open(directory)?.sync_all()
    }

    fn trailing_number(id: &str) -> Option<u64> {
        id.rsplit('-').next()?.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn a_number_that_cannot_be_kept_hands_out_no_id_and_a_restart_continues_above_it() {
        let directory = std::env::temp_dir().join(format!("launchpi-ids-{}", std::process::id()));
        fs::create_dir_all(&directory).expect("a scratch directory");
        let mark = directory.join("panel");
        let mint = IdMint::seeded("panel-", []);
        mint.keep_in(mark.clone()).expect("a writable directory");
        assert_eq!(mint.mint(|_| false), Ok("panel-1".to_string()));

        fs::create_dir(mark.with_extension("tmp")).expect("something in the way of the write");
        assert!(mint.mint(|_| false).is_err());
        assert_eq!(mint.last(), 1);

        fs::remove_dir(mark.with_extension("tmp")).expect("the way is clear again");
        assert_eq!(mint.mint(|_| false), Ok("panel-2".to_string()));

        let restarted = IdMint::seeded("panel-", []);
        restarted.keep_in(mark).expect("the saved mark reads back");
        assert_eq!(restarted.mint(|_| false), Ok("panel-3".to_string()));
        fs::remove_dir_all(&directory).expect("clean up");
    }
}
