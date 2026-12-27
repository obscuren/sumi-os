//! Only the recipes named in the reviewed list enter the sealed image. Ignore
//! other files in a checkout, including any other files in a recipe folder.
//! App bundles have a separate, optional directory of untrusted recipes.

use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

// Match sumi_ai::Skills without linking the framework into the image builder.
const MAX: usize = 24;
const NAME_MAX: usize = 64;
const FILE_MAX: u64 = 8192 + 256;

fn directory(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_dir() {
        return Err(format!("{}: expected a directory", path.display()));
    }
    Ok(())
}

fn read(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let error = |e| format!("{}: {e}", path.display());
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(error)?;
    let meta = file.metadata().map_err(error)?;
    if !meta.is_file() || meta.len() > max {
        return Err(format!(
            "{}: expected a regular file of at most {max} bytes",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).map_err(error)?;
    if bytes.len() as u64 != meta.len() {
        return Err(format!("{}: size changed while reading", path.display()));
    }
    Ok(bytes)
}

fn valid_name(name: &str) -> bool {
    name.len() <= NAME_MAX
        && name.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Check the same narrow layout on input and before replacing an older
/// bundle. Never include a neighbouring draft or remove an unrelated file.
pub(crate) fn bundle(project: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let root = project.join("skills");
    match root.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(meta) if meta.is_dir() => (),
        _ => return Err(format!("{}: expected a directory", root.display())),
    }
    let mut files = Vec::new();
    for folder in fs::read_dir(&root).map_err(|e| e.to_string())? {
        let folder = folder.map_err(|e| e.to_string())?;
        let name = folder
            .file_name()
            .into_string()
            .map_err(|_| "invalid skill folder")?;
        if files.len() == MAX || !valid_name(&name) {
            return Err(format!(
                "expected up to {MAX} app skill folders with valid names"
            ));
        }
        directory(&folder.path())?;
        let mut entries = fs::read_dir(folder.path()).map_err(|e| e.to_string())?;
        let file = entries.next().transpose().map_err(|e| e.to_string())?;
        if file.is_none_or(|file| file.file_name() != "SKILL.md") || entries.next().is_some() {
            return Err(format!("skills/{name} must contain only SKILL.md"));
        }
        let path = format!("skills/{name}/SKILL.md");
        let bytes = read(&project.join(&path), FILE_MAX)?;
        files.push((path, bytes));
    }
    Ok(files)
}

pub(super) fn files(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    directory(&root.join("share"))?;
    directory(&root.join("share/skills"))?;
    let list = read(
        &root.join("share/skills.txt"),
        (MAX * (NAME_MAX + 1)) as u64,
    )?;
    let list = std::str::from_utf8(&list).map_err(|e| format!("share/skills.txt: {e}"))?;
    let mut files = Vec::new();
    let mut last = "";
    for name in list.lines() {
        if files.len() == MAX || name <= last || !valid_name(name) {
            return Err(format!(
                "share/skills.txt:{}: expected up to {MAX} distinct skill names in sorted order",
                files.len() + 1
            ));
        }
        last = name;
        directory(&root.join(format!("share/skills/{name}")))?;
        let path = format!("share/skills/{name}/SKILL.md");
        let bytes = read(&root.join(&path), FILE_MAX)?;
        files.push((path, bytes));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_skills_are_bounded_and_never_follow_links_or_include_drafts() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert!(bundle(root).unwrap().is_empty());
        let skills = root.join("skills");
        let dir = skills.join("orders");
        fs::create_dir_all(&dir).unwrap();
        assert!(bundle(root).is_err());
        let file = dir.join("SKILL.md");
        symlink(root.join("private"), &file).unwrap();
        fs::write(root.join("private"), "private").unwrap();
        assert!(bundle(root).is_err());
        fs::remove_file(&file).unwrap();
        fs::write(&file, vec![b'x'; FILE_MAX as usize + 1]).unwrap();
        assert!(bundle(root).is_err());
        fs::write(&file, "ok").unwrap();
        symlink(&dir, skills.join("copy")).unwrap();
        assert!(bundle(root).is_err());
        fs::remove_file(skills.join("copy")).unwrap();
        fs::write(dir.join("notes"), "draft").unwrap();
        assert!(bundle(root).is_err());
        fs::remove_file(dir.join("notes")).unwrap();
        for n in 1..=MAX {
            let extra = skills.join(format!("note-{n}"));
            fs::create_dir(&extra).unwrap();
            fs::write(extra.join("SKILL.md"), "ok").unwrap();
            assert_eq!(bundle(root).is_ok(), n < MAX);
        }
    }

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let share = dir.path().join("share");
        fs::create_dir_all(share.join("skills/a")).unwrap();
        fs::write(share.join("skills.txt"), "a\n").unwrap();
        fs::write(share.join("skills/a/SKILL.md"), b"recipe").unwrap();
        dir
    }

    #[test]
    fn the_manifest_alone_selects_files_and_must_be_unambiguous() {
        let dir = fixture();
        let root = dir.path();
        let share = root.join("share");
        fs::create_dir(share.join("skills/b")).unwrap();
        fs::write(share.join("skills/b/SKILL.md"), b"other").unwrap();
        fs::write(share.join("skills/a/notes"), b"draft").unwrap();
        assert_eq!(
            files(root).unwrap(),
            [("share/skills/a/SKILL.md".into(), b"recipe".to_vec())]
        );
        fs::create_dir(share.join("skills/a--b")).unwrap();
        fs::write(share.join("skills/a--b/SKILL.md"), b"bad name").unwrap();
        for list in ["a\na", "b\na", "a\n\n", "../a", "missing", "a--b", "A"] {
            fs::write(share.join("skills.txt"), list).unwrap();
            assert!(files(root).is_err(), "{list}");
        }
        let mut list = String::new();
        for i in 0..=MAX {
            let name = format!("entry-{i:02}");
            let folder = share.join("skills").join(&name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("SKILL.md"), b"x").unwrap();
            list.push_str(&format!("{name}\n"));
            fs::write(share.join("skills.txt"), &list).unwrap();
            assert_eq!(files(root).is_ok(), i < MAX);
        }
    }

    #[test]
    fn a_listed_recipe_must_exist_and_fit_in_the_loader_buffer() {
        let dir = fixture();
        let path = dir.path().join("share/skills/a/SKILL.md");
        fs::write(&path, vec![b'x'; FILE_MAX as usize]).unwrap();
        assert!(files(dir.path()).is_ok());
        fs::write(&path, vec![b'x'; FILE_MAX as usize + 1]).unwrap();
        assert!(files(dir.path()).is_err());
        fs::remove_file(&path).unwrap();
        assert!(files(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn no_part_of_a_system_recipe_path_can_be_a_symlink() {
        for name in [
            "share",
            "share/skills.txt",
            "share/skills",
            "share/skills/a",
            "share/skills/a/SKILL.md",
        ] {
            let dir = fixture();
            let path = dir.path().join(name);
            let moved = dir.path().join("moved");
            fs::rename(&path, &moved).unwrap();
            std::os::unix::fs::symlink(moved, path).unwrap();
            assert!(files(dir.path()).is_err(), "{name}");
        }
    }
}
