//! Untrusted entries from app bundles live for one question and are never
//! merged into the catalogue that supplies trusted instructions.
use kami::WindowRow;
use sumi_ai::{AppSkill, Code, Skills, Stop};

pub(crate) fn eligible(row: &WindowRow) -> bool {
    row.here && !row.minimized && row.describes && row.generation != 0
}

#[cfg(target_os = "sumi")]
pub(crate) fn list(generation: u64, window: u64, stop: &Stop) -> Vec<AppSkill> {
    use std::time::{Duration, Instant};
    use sumi_exchange::recipes::client;
    let start = Instant::now();
    let done = || stop.stopped() || start.elapsed() >= Duration::from_secs(1);
    let Some(names) = client::app_list(generation, window, done) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for name in names.into_iter().take(Skills::MAX) {
        if done() {
            break;
        }
        let bytes = client::app_read(generation, window, &name, done);
        if let Some(file) = bytes.and_then(|data| AppSkill::new(&name, data)) {
            files.push(file);
        }
    }
    files
}

#[cfg(target_os = "sumi")]
pub(crate) fn read(generation: u64, window: u64, name: &str, stop: &Stop) -> Option<AppSkill> {
    let bytes =
        sumi_exchange::recipes::client::app_read(generation, window, name, || stop.stopped())?;
    AppSkill::new(name, bytes)
}

#[cfg(not(target_os = "sumi"))]
pub(crate) fn list(_: u64, _: u64, _: &Stop) -> Vec<AppSkill> {
    Vec::new()
}

#[cfg(not(target_os = "sumi"))]
pub(crate) fn read(_: u64, _: u64, _: &str, _: &Stop) -> Option<AppSkill> {
    None
}

pub(crate) struct Entry {
    pub id: String,
    pub window: usize,
    pub skill: AppSkill,
    call: u16,
    issued: bool,
}

/// The window index refers to the immutable label in Search::known.
/// A clipped catalogue line or a second call in the same response cannot
/// introduce a usable name. Only a later request can do so.
pub(crate) struct Catalogue {
    seed: u32,
    next: usize,
    entries: Vec<Entry>,
    reserved: Vec<String>,
}

impl Catalogue {
    pub fn new(seed: [u8; 4], skills: &Skills) -> Self {
        Self {
            seed: u32::from_be_bytes(seed),
            next: 1,
            entries: Vec::new(),
            reserved: skills.iter().map(|(name, _)| name.to_owned()).collect(),
        }
    }

    pub fn has_room(&self) -> bool {
        self.next <= Skills::MAX && self.entries.len() + self.reserved.len() < Skills::MAX
    }

    // Keep an app ID distinct even from a trusted skill with a name of this
    // form. If the ID could disclose the code, leave it unused as well.
    fn next_id(&mut self, code: &Code) -> Option<String> {
        while self.has_room() {
            let id = format!("r-{:08x}-{}", self.seed, self.next);
            self.next += 1;
            if !self.reserved.contains(&id)
                && Code::draw(Some(code), &[&format!("name:{id}")], &mut || None).is_some()
            {
                return Some(id);
            }
        }
        None
    }

    pub fn include(&mut self, call: u16, window: usize, files: Vec<AppSkill>, code: &Code) {
        if files.len() > Skills::MAX {
            return;
        }
        let mut seen = std::collections::BTreeSet::new();
        if files.iter().any(|file| !seen.insert(file.name())) {
            return;
        }
        for skill in files {
            if self
                .entries
                .iter()
                .any(|e| e.window == window && e.skill == skill && e.issued)
            {
                continue;
            }
            let Some(id) = self.next_id(code) else {
                break;
            };
            self.entries.push(Entry {
                id,
                window,
                skill,
                call,
                issued: false,
            });
        }
    }

    pub fn for_call(&self, call: u16) -> Vec<(&str, &AppSkill)> {
        self.entries
            .iter()
            .filter(|e| e.call == call)
            .map(|e| (e.id.as_str(), &e.skill))
            .collect()
    }

    pub fn sent(&mut self, call: u16, result: &str) {
        for entry in self.entries.iter_mut().filter(|e| e.call == call) {
            entry.issued = AppSkill::was_listed(&entry.id, result);
        }
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.issued && e.id == id)
    }
}
