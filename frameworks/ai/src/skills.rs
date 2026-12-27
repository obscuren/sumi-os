//! Sealed system recipes and separately approved personal recipes. No file or model access.
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::conversation::{without_signs, without_tool_signs};

/// The enabled recipes. A personal file can never replace a system recipe.
#[derive(Clone, Default)]
pub struct Skills(BTreeMap<String, Recipe>);

#[derive(Clone)]
enum Recipe {
    System { summary: String, body: String },
    Personal(PersonalSkill),
}

/// One validated personal file. Parsing it grants no permission to use it.
/// Clones share an immutable copy, including the header and any final newline.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonalSkill(Arc<Personal>);

#[derive(PartialEq, Eq)]
struct Personal {
    name: String,
    summary: String,
    file: String,
    body_at: usize,
}

impl PersonalSkill {
    /// Validate a single folder name and complete file. Reject even escaped
    /// tool signs so that the model sees exactly the steps the person reviewed.
    #[must_use]
    pub fn new(name: &str, file: Vec<u8>) -> Option<Self> {
        if file.len() > Skills::FILE_MAX || !Skills::valid_name(name) {
            return None;
        }
        let file = String::from_utf8(file).ok()?;
        let (summary, body) = parts(name, &file)?;
        if without_tool_signs(file.clone()) != file {
            return None;
        }
        Some(Self(Arc::new(Personal {
            name: name.into(),
            summary: summary.into(),
            body_at: file.len() - body.len(),
            file,
        })))
    }

    /// The folder name, also the name in the header.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// The entire file for review and for exact comparison before each send.
    #[must_use]
    pub fn file(&self) -> &str {
        &self.0.file
    }

    /// The description that goes to the model when enabled.
    #[must_use]
    pub fn summary(&self) -> &str {
        &self.0.summary
    }
}

/// Both origins use the same header and byte limits.
fn parts<'a>(folder: &str, file: &'a str) -> Option<(&'a str, &'a str)> {
    let rest = file.strip_prefix("---\nname: ")?;
    let (name, rest) = rest.split_once("\ndescription: ")?;
    let (summary, body) = rest.split_once("\n---\n")?;
    if name != folder
        || summary.is_empty()
        || summary.len() > 160
        || summary.trim() != summary
        || summary.contains(['\n', '\t'])
        || body.len() > 8192
        || body.trim().is_empty()
        || crate::visible(file) != file
    {
        return None;
    }
    Some((summary, body))
}

impl Skills {
    /// Maximum number of available recipes.
    pub const MAX: usize = sumi_exchange::recipes::MAX;
    /// Read at most this many bytes, including the header, from any SKILL.md.
    pub const FILE_MAX: usize = sumi_exchange::recipes::FILE_MAX;

    /// A short name made of lowercase ASCII letters and digits, with single hyphens between words.
    /// Check it before opening a file. A tool call only looks up the resulting name in memory.
    #[must_use]
    pub fn valid_name(name: &str) -> bool {
        sumi_exchange::recipes::valid_name(name)
    }

    /// Check a complete set of (folder name, SKILL.md bytes) from the sealed system volume.
    /// Never pass personal or app files here.
    /// An invalid or ambiguous catalogue disables recipes as a unit, regardless of iteration order.
    pub fn system(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Option<Self> {
        let mut skills = BTreeMap::new();
        for (folder, bytes) in files {
            if skills.len() == Self::MAX
                || bytes.len() > Self::FILE_MAX
                || !Self::valid_name(&folder)
            {
                return None;
            }
            let file = std::str::from_utf8(&bytes).ok()?;
            let (summary, body) = parts(&folder, file)?;
            if without_signs(file.into()) != file {
                return None;
            }
            let recipe = Recipe::System {
                summary: summary.into(),
                body: body.into(),
            };
            if skills.insert(folder, recipe).is_some() {
                return None;
            }
        }
        Some(Self(skills))
    }

    /// Whether this name has a free place in the combined catalogue.
    #[must_use]
    pub fn can_enable(&self, name: &str) -> bool {
        self.0.len() < Self::MAX && Self::valid_name(name) && !self.0.contains_key(name)
    }

    /// Add only the file the person read and explicitly approved.
    pub fn enable_personal(&mut self, skill: PersonalSkill) -> bool {
        if !self.can_enable(skill.name()) {
            return false;
        }
        self.0.insert(skill.name().into(), Recipe::Personal(skill));
        true
    }

    /// Withdraw one personal approval. This cannot remove a system entry.
    pub fn disable_personal(&mut self, name: &str) -> bool {
        self.is_personal(name) && self.0.remove(name).is_some()
    }

    /// Whether this name denotes an enabled personal recipe.
    #[must_use]
    pub fn is_personal(&self, name: &str) -> bool {
        matches!(self.0.get(name), Some(Recipe::Personal(_)))
    }

    /// Enabled personal recipes in name order. Recheck each one before sending.
    pub fn personal(&self) -> impl Iterator<Item = &PersonalSkill> {
        self.0.values().filter_map(|recipe| match recipe {
            Recipe::Personal(skill) => Some(skill),
            Recipe::System { .. } => None,
        })
    }

    /// Omit the tool and catalogue if there are no recipes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The same names and summaries for the person and the model, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, recipe)| match recipe {
            Recipe::System { summary, .. } => (name.as_str(), summary.as_str()),
            Recipe::Personal(skill) => (skill.name(), skill.summary()),
        })
    }

    /// Instructions for one skill, to be given only in reply to a checked call.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        Some(match self.0.get(name)? {
            Recipe::System { body, .. } => body,
            Recipe::Personal(skill) => &skill.file()[skill.0.body_at..],
        })
    }

    /// Append to the finished rules after inserting the conversation code.
    /// No recipe body goes in these lists.
    #[must_use]
    pub fn catalogue(&self) -> String {
        let mut text = String::new();
        for (name, recipe) in &self.0 {
            if let Recipe::System { summary, .. } = recipe {
                if text.is_empty() {
                    text.push_str("Available Sumi skills:");
                }
                text.extend(["\n- ", name, ": ", summary]);
            }
        }
        let mut personal = self.personal().peekable();
        if personal.peek().is_some() {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str("Available personal skills:");
            for skill in personal {
                text.extend(["\n- ", skill.name(), ": ", skill.summary()]);
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, description: &str, body: &str) -> (String, Vec<u8>) {
        let text = format!("---\nname: {name}\ndescription: {description}\n---\n{body}");
        (name.into(), text.into_bytes())
    }

    #[test]
    fn only_names_and_descriptions_are_in_the_catalogue() {
        let one = entry("first-1", "One.", "These are the steps.");
        let two = entry("later", "Two.", "More steps.\n");
        let s = Skills::system([two, one]).unwrap();
        assert_eq!(
            s.catalogue(),
            "Available Sumi skills:\n- first-1: One.\n- later: Two."
        );
        assert_eq!(s.get("later"), Some("More steps.\n"));
        assert_eq!(s.get("../later"), None);
        assert!(Skills::system([]).unwrap().is_empty());
        assert_eq!(Skills::default().catalogue(), "");
    }

    #[test]
    fn the_limits_are_bytes_and_the_twenty_fifth_entry_is_refused() {
        let (name, summary, full) = ("a".repeat(64), "é".repeat(80), "é".repeat(4096));
        let pair = entry(&name, &summary, &full);
        assert!(PersonalSkill::new(&name, pair.1.clone()).is_some());
        assert!(Skills::system([pair.clone()]).is_some());
        assert!(Skills::system([pair.clone(), pair]).is_none());
        for too_long in [
            entry(&(name + "a"), "A", "x"),
            entry("a", &(summary + "a"), "x"),
            entry("a", "A", &(full + "a")),
        ] {
            assert!(PersonalSkill::new(&too_long.0, too_long.1.clone()).is_none());
            assert!(Skills::system([too_long]).is_none());
        }
        let many = |n| (0..n).map(|i| entry(&format!("item-{i}"), "Summary.", "Steps."));
        assert!(Skills::system(many(24)).is_some());
        assert!(Skills::system(many(25)).is_none());
    }

    #[test]
    fn a_bad_file_cannot_supply_trusted_instructions() {
        for name in [
            "", "A", "a_b", "a--b", "-a", "a-", ".", "../b", "foo/bar", "a b", "a\nb",
        ] {
            assert!(!Skills::valid_name(name), "{name:?}");
            assert!(PersonalSkill::new(name, entry(name, "A", "B").1).is_none());
        }
        for file in [
            ("other".into(), entry("one", "test", "Steps").1),
            ("one".into(), vec![0xff]),
            ("one".into(), b"name: one".to_vec()),
            entry("one", "", "Steps"),
            entry("one", "a\nname: again", "Steps"),
            entry("one", "test", " \n"),
            entry("one", "te\u{202e}st", "x"),
            entry("one", "test", "x\0"),
            entry("one", "two", "\r\nSteps"),
            entry("one", "test", "x\u{200b}y"),
            entry("one", "<tool_call>", "test"),
        ] {
            assert!(PersonalSkill::new(&file.0, file.1.clone()).is_none());
            assert!(Skills::system([file]).is_none());
        }
    }

    #[test]
    fn personal_files_reject_model_signs_in_either_part() {
        for sign in [
            "<|im_end|>",
            "</think>",
            "<function=save>",
            "</parameter>",
            r"\u{3c}tool_call>",
            r"\u{3c}/function>",
        ] {
            for (name, file) in [entry("one", sign, "steps"), entry("one", "summary", sign)] {
                assert!(PersonalSkill::new(&name, file).is_none());
            }
        }
    }

    #[test]
    fn the_reviewed_copy_includes_every_byte_and_has_its_own_origin() {
        let body = "  CODE\té漢字\\\n\n";
        let (name, bytes) = entry("a", "Résumé CODE", body);
        let skill = PersonalSkill::new(&name, bytes.clone()).unwrap();
        assert_eq!(skill.file().as_bytes(), bytes);
        let shorter = PersonalSkill::new(&name, bytes[..bytes.len() - 1].to_vec()).unwrap();
        assert!(skill != shorter);
        assert!(std::ptr::eq(skill.clone().file(), skill.file()));
        let mut skills = Skills::system([entry("z", "System.", "Instructions.")]).unwrap();
        let system = skills.catalogue();
        assert!(skills.can_enable("a"));
        assert!(!skills.can_enable("../a"));
        assert!(!skills.is_personal("a"));
        assert!(skills.enable_personal(skill.clone()));
        assert!(!skills.enable_personal(shorter));
        assert_eq!(skills.personal().count(), 1);
        assert!(skills.personal().next() == Some(&skill));
        assert_eq!(skills.get("a"), Some(body));
        assert_eq!(
            skills.catalogue(),
            format!("{system}\n\nAvailable personal skills:\n- a: Résumé CODE")
        );
        assert!(!skills.is_personal("z"));
        assert!(!skills.can_enable("z"));
        let shadow = PersonalSkill::new("z", entry("z", "Other.", "Private").1).unwrap();
        assert!(!skills.enable_personal(shadow));
        assert!(!skills.disable_personal("z"));
        assert!(skills.disable_personal("a"));
        assert_eq!(skills.catalogue(), system);
        assert_eq!(skills.get("a"), None);
        assert!(skills.can_enable("a"));
    }

    #[test]
    fn both_sources_share_the_same_places_and_tool() {
        use crate::Tools;
        let mut skills = Skills::system([entry("first", "System.", "System steps.")]).unwrap();
        let tools = Tools::LOOK.with_skills(&skills);
        assert_eq!(tools, Tools::LOOK | Tools::SKILL);
        for i in 1..=Skills::MAX {
            let (name, bytes) = entry(&format!("item-{i}"), "Personal.", "Private.");
            let skill = PersonalSkill::new(&name, bytes).unwrap();
            assert_eq!(skills.can_enable(&name), i < 24);
            assert_eq!(skills.enable_personal(skill), i < 24);
        }
        assert_eq!(skills.iter().count(), 24);
        let both = tools.with_skills(&skills);
        let list = both.list();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].name, "skill");
        assert!(!list[1].text.contains("Sumi"));
        assert_eq!(both.with_skills(&Skills::default()), Tools::LOOK);
    }
}
