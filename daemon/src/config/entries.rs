use std::{
    collections::HashMap,
    fmt::Display,
    hash::Hash,
    path::{Path, PathBuf},
};

use crate::surfaces::problems::ConfigProblemKind;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntrySource {
    file: PathBuf,
    entry: usize,
}

impl EntrySource {
    pub fn new(file: &Path, entry: usize) -> Self {
        Self {
            file: file.to_path_buf(),
            entry,
        }
    }

    pub fn entry(&self) -> usize {
        self.entry
    }

    pub fn place(&self, field: Option<&str>) -> String {
        let place = format!("{}, entry {}", self.file_name(), self.entry);
        field.map_or(place.clone(), |field| format!("{place}, field {field}"))
    }

    pub fn place_with(&self, other: &Self) -> String {
        format!(
            "{}, entries {} and {}",
            self.file_name(),
            self.entry,
            other.entry
        )
    }

    pub fn file_name(&self) -> String {
        self.file.file_name().map_or_else(
            || self.file.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

#[derive(Debug)]
pub struct Entry<T> {
    pub value: T,
    pub source: EntrySource,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cause {
    Repeats {
        kept_id: String,
        kept_name: String,
        kept_source: EntrySource,
        kept_loaded: bool,
        shared: String,
    },
    Invalid(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Skipped {
    pub kind: ConfigProblemKind,
    pub id: String,
    pub name: String,
    pub source: EntrySource,
    pub cause: Cause,
}

#[derive(Debug)]
pub struct Loaded<T> {
    pub entries: Vec<Entry<T>>,
    pub skipped: Vec<Skipped>,
}

impl<T> Loaded<T> {
    pub fn from_values(values: Vec<T>, file: &Path) -> Self {
        Self {
            entries: values
                .into_iter()
                .enumerate()
                .map(|(index, value)| Entry {
                    value,
                    source: EntrySource::new(file, index + 1),
                })
                .collect(),
            skipped: Vec::new(),
        }
    }

    pub fn into_values(self) -> Vec<T> {
        self.entries.into_iter().map(|entry| entry.value).collect()
    }

    pub fn keep_first<K: Hash + Eq>(
        rows: Vec<T>,
        file: &Path,
        keys: impl Fn(&T) -> Vec<K>,
        id_and_name: impl Fn(&T) -> (String, String),
        shared: impl Fn(&K) -> (ConfigProblemKind, String),
    ) -> Self {
        let mut first_of: HashMap<K, usize> = HashMap::with_capacity(rows.len());
        let mut entries: Vec<Entry<T>> = Vec::with_capacity(rows.len());
        let mut skipped = Vec::new();
        for (position, row) in rows.into_iter().enumerate() {
            let source = EntrySource::new(file, position + 1);
            let row_keys = keys(&row);
            let held = row_keys
                .iter()
                .find_map(|key| first_of.get(key).map(|&held_at| (key, held_at)));
            if let Some((key, held_at)) = held {
                let kept = &entries[held_at];
                let (kept_id, kept_name) = id_and_name(&kept.value);
                let (id, name) = id_and_name(&row);
                let (kind, shared) = shared(key);
                skipped.push(Skipped {
                    kind,
                    id,
                    name,
                    source,
                    cause: Cause::Repeats {
                        kept_id,
                        kept_name,
                        kept_source: kept.source.clone(),
                        kept_loaded: true,
                        shared,
                    },
                });
                continue;
            }
            for key in row_keys {
                first_of.insert(key, entries.len());
            }
            entries.push(Entry { value: row, source });
        }
        Self { entries, skipped }
    }

    pub fn keep_valid<U, E: Display>(
        self,
        kind: ConfigProblemKind,
        id_and_name: impl Fn(&T) -> (String, String),
        convert: impl Fn(T) -> Result<U, E>,
    ) -> Loaded<U> {
        let mut skipped = self.skipped;
        let mut entries = Vec::with_capacity(self.entries.len());
        let mut invalid_rows = Vec::new();
        for Entry { value, source } in self.entries {
            let (id, name) = id_and_name(&value);
            match convert(value) {
                Ok(value) => entries.push(Entry { value, source }),
                Err(error) => {
                    invalid_rows.push(source.clone());
                    skipped.push(Skipped {
                        kind,
                        id,
                        name,
                        source,
                        cause: Cause::Invalid(error.to_string()),
                    });
                }
            }
        }
        for repeat in &mut skipped {
            if let Cause::Repeats {
                kept_source,
                kept_loaded,
                ..
            } = &mut repeat.cause
            {
                *kept_loaded = !invalid_rows.contains(kept_source);
            }
        }
        skipped.sort_by_key(|skipped| skipped.source.entry());
        Loaded { entries, skipped }
    }
}
