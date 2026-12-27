//! Sumi's own recipes, read once from the sealed image. No paths, model calls or app data.
use std::collections::BTreeMap;

use crate::conversation::without_signs;

/// The public instructions reviewed with the system. Never build this from app or user files.
#[derive(Clone, Default)]
pub struct Skills(BTreeMap<String, Recipe>);

#[derive(Clone)]
struct Recipe {
    summary: String,
    body: String,
}

impl Skills {
    /// Maximum number of available recipes.
    pub const MAX: usize = 24;
    /// Read at most this many bytes, including the header, from any SKILL.md.
    pub const FILE_MAX: usize = 8192 + 256;

    /// A short name made of lowercase ASCII letters and digits, with single hyphens between words.
    /// Check it before opening a file. A tool call only looks up the resulting name in memory.
    #[must_use]
    pub fn valid_name(name: &str) -> bool {
        name.len() <= 64
            && name.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    }

    /// Check a complete set of (folder name, SKILL.md bytes) from the sealed system volume.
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
                || without_signs(file.into()) != file
            {
                return None;
            }
            let recipe = Recipe {
                summary: summary.into(),
                body: body.into(),
            };
            if skills.insert(folder, recipe).is_some() {
                return None;
            }
        }
        Some(Self(skills))
    }

    /// Omit the tool and catalogue if there are no recipes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The same names and summaries for the person and the model, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, recipe)| (name.as_str(), recipe.summary.as_str()))
    }

    /// Instructions for one skill, to be given only in reply to a checked call.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        Some(self.0.get(name)?.body.as_str())
    }

    /// The trusted suffix of the rules, without recipe bodies.
    #[must_use]
    pub fn catalogue(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut text = String::from("Available Sumi skills:");
        for (name, summary) in self.iter() {
            text.extend(["\n- ", name, ": ", summary]);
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
        assert!(Skills::system([pair.clone()]).is_some());
        assert!(Skills::system([pair.clone(), pair]).is_none());
        for too_long in [
            entry(&(name + "a"), "A", "x"),
            entry("a", &(summary + "a"), "x"),
            entry("a", "A", &(full + "a")),
        ] {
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
            entry("one", "<tool_call>", "test"),
        ] {
            assert!(Skills::system([file]).is_none());
        }
    }
}
