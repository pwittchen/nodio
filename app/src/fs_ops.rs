//! File-system operations inside the workspace (SPEC §4.2–4.4). Every path coming from the UI
//! or MCP is relative to the workspace and validated with [`resolve`] first.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use nodio_core::images::{self, parent_dir};
use nodio_core::notes;

pub type Result<T> = std::result::Result<T, String>;

/// Resolves a workspace-relative path, rejecting anything that could leave the workspace
/// (`..`, absolute paths) and symlinks pointing outside of it.
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf> {
    let rel = rel.trim_start_matches('/');
    let p = Path::new(rel);
    if p.components().any(|c| !matches!(c, Component::Normal(_))) && !rel.is_empty() {
        return Err(format!("invalid path: {rel}"));
    }
    let full = root.join(p);
    // Existing paths: canonicalize to catch symlinks leading outside.
    if let (Ok(canon), Ok(root_canon)) = (full.canonicalize(), root.canonicalize())
        && !canon.starts_with(&root_canon)
    {
        return Err(format!("path outside the workspace: {rel}"));
    }
    Ok(full)
}

pub fn rel(root: &Path, abs: &Path) -> String {
    nodio_core::index::rel_path(root, abs).unwrap_or_default()
}

/// Atomic write: temp file in the same folder + rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map_or("file".into(), |n| n.to_string_lossy().into_owned());
    let tmp = dir.join(format!(".{name}.nodio-{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    // Keep the permissions of an existing file.
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub fn read_note(root: &Path, rel_path: &str) -> Result<String> {
    let p = resolve(root, rel_path)?;
    let bytes = std::fs::read(&p).map_err(|e| format!("cannot read {rel_path}: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn write_note(root: &Path, rel_path: &str, text: &str) -> Result<()> {
    let p = resolve(root, rel_path)?;
    if !is_note(&p) {
        return Err(format!("not a note: {rel_path}"));
    }
    write_atomic(&p, text.as_bytes()).map_err(|e| format!("cannot save {rel_path}: {e}"))
}

pub fn is_note(p: &Path) -> bool {
    nodio_core::index::is_note_path(p)
}

/// `base.ext`, `base 2.ext`, … — the first name not taken in `dir`.
pub fn unique_name(dir: &Path, base: &str, ext: &str) -> String {
    unique_name_sep(dir, base, ext, " ")
}

/// [`unique_name`] with the separator before the number (`_` for names made from a title).
fn unique_name_sep(dir: &Path, base: &str, ext: &str, sep: &str) -> String {
    let with_ext = |n: &str| {
        if ext.is_empty() {
            n.to_string()
        } else {
            format!("{n}.{ext}")
        }
    };
    let first = with_ext(base);
    if !exists_ci(dir, &first) {
        return first;
    }
    (2..=u32::MAX)
        .map(|i| with_ext(&format!("{base}{sep}{i}")))
        .find(|n| !exists_ci(dir, n))
        .unwrap_or(first)
}

/// macOS file systems are usually case-insensitive: treat `a.md` and `A.md` as the same.
fn exists_ci(dir: &Path, name: &str) -> bool {
    if dir.join(name).exists() {
        return true;
    }
    let lower = name.to_lowercase();
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten()
            .any(|e| e.file_name().to_string_lossy().to_lowercase() == lower)
    })
}

/// New `Untitled.md` with `# ` in `dir`.
pub fn create_note(root: &Path, dir: &str, content: &str) -> Result<String> {
    let d = resolve(root, dir)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let name = unique_name(&d, "Untitled", "md");
    let p = d.join(&name);
    write_atomic(&p, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(rel(root, &p))
}

/// What a new spreadsheet starts with (SPEC §8.11): the view in the front matter, an empty table.
const NEW_SPREADSHEET: &str = "---\nview: spreadsheet\n---\n\n|     |     |     |\n| --- | --- | --- |\n|     |     |     |\n";

/// New `Spreadsheet.md` in `dir`: a note shown as a sheet.
pub fn create_spreadsheet(root: &Path, dir: &str) -> Result<String> {
    let d = resolve(root, dir)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let p = d.join(unique_name_sep(&d, "Spreadsheet", "md", "_"));
    write_atomic(&p, NEW_SPREADSHEET.as_bytes()).map_err(|e| e.to_string())?;
    Ok(rel(root, &p))
}

/// What a new presentation starts with (SPEC §8.10): the view in the front matter, an empty title
/// slide and the divider before the next one.
const NEW_PRESENTATION: &str = "---\nview: slides\n---\n\n# \n\n---\n\n";

/// New `Slides.md` in `dir`: a note that can be shown as slides.
pub fn create_presentation(root: &Path, dir: &str) -> Result<String> {
    let d = resolve(root, dir)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let p = d.join(unique_name_sep(&d, "Slides", "md", "_"));
    write_atomic(&p, NEW_PRESENTATION.as_bytes()).map_err(|e| e.to_string())?;
    Ok(rel(root, &p))
}

/// New note named after a title (slug rules), starting with `# title`.
pub fn create_note_titled(
    root: &Path,
    dir: &str,
    title: &str,
    content: Option<&str>,
) -> Result<String> {
    let d = resolve(root, dir)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let name = match notes::slug(title) {
        Some(base) => unique_name_sep(&d, &base, "md", "_"),
        None => unique_name(&d, "Untitled", "md"),
    };
    let p = d.join(&name);
    let body = content.map_or_else(|| format!("# {}\n", title.trim()), str::to_string);
    write_atomic(&p, body.as_bytes()).map_err(|e| e.to_string())?;
    Ok(rel(root, &p))
}

pub fn create_folder(root: &Path, dir: &str, name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err("invalid folder name".into());
    }
    let d = resolve(root, dir)?;
    let unique = unique_name(&d, name, "");
    let p = d.join(unique);
    std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
    Ok(rel(root, &p))
}

fn valid_file_name(name: &str) -> Result<&str> {
    let n = name.trim();
    if n.is_empty() || n.contains('/') || n.contains('\0') || n.starts_with('.') || n.len() > 200 {
        return Err("invalid name".into());
    }
    Ok(n)
}

/// Renames a note (name without extension; the extension is kept) or folder.
pub fn rename(root: &Path, path: &str, name: &str) -> Result<String> {
    let src = resolve(root, path)?;
    let name = valid_file_name(name)?;
    let parent = src
        .parent()
        .ok_or("cannot rename the workspace")?
        .to_path_buf();
    let new_name = if src.is_file() {
        let ext = src
            .extension()
            .map_or("md".into(), |e| e.to_string_lossy().into_owned());
        let stem = name.strip_suffix(&format!(".{ext}")).unwrap_or(name);
        format!("{stem}.{ext}")
    } else {
        name.to_string()
    };
    let dest = parent.join(&new_name);
    if dest == src {
        return Ok(path.to_string());
    }
    // Case-only renames are fine; anything else must not overwrite.
    let case_only = dest.to_string_lossy().to_lowercase() == src.to_string_lossy().to_lowercase();
    if !case_only && exists_ci(&parent, &new_name) {
        return Err(format!("\"{new_name}\" already exists"));
    }
    std::fs::rename(&src, &dest).map_err(|e| e.to_string())?;
    Ok(rel(root, &dest))
}

/// Renames a note after its title (SPEC §4.2) while its file name follows the title: an
/// `Untitled…` note, or one whose stem is the slug of `previous` (the text last saved, i.e. the
/// title before this edit). `None` when it keeps its name.
pub fn rename_from_title(
    root: &Path,
    path: &str,
    text: &str,
    previous: Option<&str>,
) -> Result<Option<String>> {
    let src = resolve(root, path)?;
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    // A dated file (`2026-12-08.md`, a daily note, SPEC §4.8) keeps its name: Open Today's Note
    // finds it by that name.
    if nodio_core::templates::is_date(&stem) {
        return Ok(None);
    }
    let follows = notes::is_untitled(&stem)
        || previous.is_some_and(|p| notes::stem_follows(&stem, &notes::title(p, &stem)));
    if !follows {
        return Ok(None);
    }
    let Some(slug) = notes::explicit_title(text).and_then(|t| notes::slug(&t)) else {
        return Ok(None);
    };
    if slug == stem {
        return Ok(None);
    }
    let parent = src.parent().ok_or("no parent")?;
    let ext = src
        .extension()
        .map_or("md".into(), |e| e.to_string_lossy().into_owned());
    // A change of case only (`lisbon` → `Lisbon`) renames in place on a case-insensitive disk.
    let name = if slug.to_lowercase() == stem.to_lowercase() {
        format!("{slug}.{ext}")
    } else {
        unique_name_sep(parent, &slug, &ext, "_")
    };
    let dest = parent.join(name);
    std::fs::rename(&src, &dest).map_err(|e| e.to_string())?;
    Ok(Some(rel(root, &dest)))
}

/// Copies an image to `dir/.img/<file>`, never overwriting: `name.png` → `name-2.png`.
fn place_image(dir: &Path, file: &str) -> std::io::Result<PathBuf> {
    let img = dir.join(".img");
    std::fs::create_dir_all(&img)?;
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let mut dest = img.join(file);
    let mut n = 2;
    while dest.exists() {
        dest = img.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    Ok(dest)
}

/// Moves a note or folder into `dest_dir`. Notes take the images they reference from their
/// `.img/` along (copied when other notes in the old folder use them too) and get their image
/// paths rewritten (SPEC §4.4). Returns the new path.
pub fn move_entry(
    root: &Path,
    path: &str,
    dest_dir: &str,
    other_refs: &dyn Fn(&str) -> bool,
) -> Result<String> {
    let src = resolve(root, path)?;
    let dest_d = resolve(root, dest_dir)?;
    if !dest_d.is_dir() {
        return Err("destination is not a folder".into());
    }
    let name = src
        .file_name()
        .ok_or("invalid path")?
        .to_string_lossy()
        .into_owned();
    if src.parent() == Some(dest_d.as_path()) {
        return Ok(path.to_string());
    }
    if src.is_dir() && dest_d.starts_with(&src) {
        return Err("cannot move a folder into itself".into());
    }
    let (stem, ext) = match src.extension() {
        Some(e) if src.is_file() => (
            src.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            e.to_string_lossy().into_owned(),
        ),
        _ => (name.clone(), String::new()),
    };
    let new_name = unique_name(&dest_d, &stem, &ext);
    let dest = dest_d.join(&new_name);
    let new_rel = rel(root, &dest);
    if src.is_dir() {
        std::fs::rename(&src, &dest).map_err(|e| e.to_string())?;
        return Ok(new_rel);
    }
    if !is_note(&src) {
        std::fs::rename(&src, &dest).map_err(|e| e.to_string())?;
        return Ok(new_rel);
    }
    let text = read_note(root, path)?;
    let old_dir = parent_dir(path).to_string();
    let old_img = if old_dir.is_empty() {
        ".img/".to_string()
    } else {
        format!("{old_dir}/.img/")
    };
    let mut moved: HashMap<String, String> = HashMap::new();
    for img in images::local_images(path, &text) {
        if !img.starts_with(&old_img) || img[old_img.len()..].contains('/') {
            continue;
        }
        let Ok(src_img) = resolve(root, &img) else {
            continue;
        };
        if !src_img.is_file() {
            continue;
        }
        let file = img[old_img.len()..].to_string();
        let target = place_image(&dest_d, &file).map_err(|e| e.to_string())?;
        if other_refs(&img) {
            std::fs::copy(&src_img, &target).map_err(|e| e.to_string())?;
        } else {
            std::fs::rename(&src_img, &target).map_err(|e| e.to_string())?;
        }
        moved.insert(img, rel(root, &target));
    }
    let new_text = images::rewrite_for_move(&text, path, &new_rel, &moved);
    write_atomic(&dest, new_text.as_bytes()).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::remove_file(&src) {
        let _ = std::fs::remove_file(&dest);
        return Err(e.to_string());
    }
    Ok(new_rel)
}

pub fn duplicate(root: &Path, path: &str) -> Result<String> {
    let src = resolve(root, path)?;
    let parent = src.parent().ok_or("invalid path")?;
    if src.is_dir() {
        let name = unique_name(
            parent,
            &format!(
                "{} copy",
                src.file_name().unwrap_or_default().to_string_lossy()
            ),
            "",
        );
        let dest = parent.join(name);
        copy_dir(&src, &dest).map_err(|e| e.to_string())?;
        return Ok(rel(root, &dest));
    }
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    let ext = src
        .extension()
        .map_or(String::new(), |e| e.to_string_lossy().into_owned());
    let name = unique_name(parent, &format!("{stem} copy"), &ext);
    let dest = parent.join(name);
    std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    Ok(rel(root, &dest))
}

fn copy_dir(src: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &dest.join(e.file_name()))?;
        } else {
            std::fs::copy(&p, dest.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Moves entries to the macOS Trash. Returns what was trashed (absolute paths) for Undo.
pub fn trash_paths(paths: &[PathBuf]) -> Result<()> {
    trash::delete_all(paths).map_err(|e| format!("could not move to Trash: {e}"))
}

/// Puts back trashed items (the most recent with each original path).
#[cfg(target_os = "macos")]
pub fn restore_from_trash(paths: &[PathBuf]) -> Result<()> {
    // The `trash` crate can't list the macOS Trash; find the files in ~/.Trash by name.
    let trash_dir = dirs::home_dir().ok_or("no home")?.join(".Trash");
    for original in paths {
        let name = original
            .file_name()
            .ok_or("invalid")?
            .to_string_lossy()
            .into_owned();
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.clone(), String::new()),
        };
        let candidate = std::fs::read_dir(&trash_dir)
            .map_err(|e| format!("cannot read the Trash: {e}"))?
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n == name || (n.starts_with(&stem) && n.ends_with(&ext))
            })
            .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
        let Some(c) = candidate else {
            return Err(format!("{name} is no longer in the Trash"));
        };
        if let Some(parent) = original.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::rename(c.path(), original).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn restore_from_trash(_paths: &[PathBuf]) -> Result<()> {
    Err("Undo is only supported on macOS".into())
}

/// Saves image bytes for a note into `<note dir>/.img/<note-slug>-<yyyymmdd-hhmmss>[-n].<ext>`.
/// Returns the path relative to the note (`.img/…`).
pub fn import_image_bytes(root: &Path, note: &str, bytes: &[u8], ext: &str) -> Result<String> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let ext = if ext == "jpeg" {
        "jpg".to_string()
    } else {
        ext
    };
    if !images::IMAGE_EXTS.contains(&ext.as_str()) {
        return Err(format!("unsupported image type: {ext}"));
    }
    let note_abs = resolve(root, note)?;
    let dir = note_abs.parent().ok_or("invalid note")?;
    let stem = note_abs.file_stem().unwrap_or_default().to_string_lossy();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = format!("{}-{stamp}", notes::file_slug(&stem));
    let dest = place_image(dir, &format!("{base}.{ext}")).map_err(|e| e.to_string())?;
    write_atomic(&dest, bytes).map_err(|e| e.to_string())?;
    let dest = if ext == "heic" {
        convert_heic(&dest)?
    } else {
        dest
    };
    Ok(format!(
        ".img/{}",
        dest.file_name().unwrap_or_default().to_string_lossy()
    ))
}

/// Imports an image file (absolute path from a picker / drop).
pub fn import_image_path(root: &Path, note: &str, path: &Path) -> Result<String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    import_image_bytes(root, note, &bytes, &ext)
}

/// HEIC → JPEG with the system's `sips` (SPEC §4.4).
fn convert_heic(src: &Path) -> Result<PathBuf> {
    let dest = src.with_extension("jpg");
    let dest = if dest.exists() {
        src.with_file_name(format!(
            "{}-1.jpg",
            src.file_stem().unwrap_or_default().to_string_lossy()
        ))
    } else {
        dest
    };
    let status = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg"])
        .arg(src)
        .arg("--out")
        .arg(&dest)
        .output()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(src);
    if !status.status.success() {
        return Err("could not convert the HEIC image".into());
    }
    Ok(dest)
}

/// Copies files dropped from Finder into a folder: `.md` files are copied, images go into the
/// folder's `.img/` (with a new note linking them when `with_note`). Returns created notes.
pub fn import_files(
    root: &Path,
    dir: &str,
    paths: &[PathBuf],
    with_note: bool,
) -> Result<Vec<String>> {
    let d = resolve(root, dir)?;
    let mut notes_created = Vec::new();
    let mut image_links = Vec::new();
    for p in paths {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_note(p) {
            let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "md"));
            let dest = d.join(unique_name(&d, stem, ext));
            std::fs::copy(p, &dest).map_err(|e| e.to_string())?;
            notes_created.push(rel(root, &dest));
        } else if images::is_image_path(&name) {
            let dest = place_image(&d, &name).map_err(|e| e.to_string())?;
            std::fs::copy(p, &dest).map_err(|e| e.to_string())?;
            let dest = if dest
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("heic"))
            {
                convert_heic(&dest)?
            } else {
                dest
            };
            image_links.push(format!(
                "![](.img/{})",
                dest.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .replace(' ', "%20")
            ));
        }
    }
    if with_note && !image_links.is_empty() {
        let content = format!("# Images\n\n{}\n", image_links.join("\n\n"));
        notes_created.push(create_note_titled(root, dir, "Images", Some(&content))?);
    }
    Ok(notes_created)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("trips/.img")).unwrap();
        std::fs::create_dir_all(d.path().join("work")).unwrap();
        d
    }

    #[test]
    fn resolve_rejects_escapes() {
        let d = ws();
        assert!(resolve(d.path(), "../x").is_err());
        assert!(resolve(d.path(), "a/../../x").is_err());
        assert!(resolve(d.path(), "trips/x.md").is_ok());
        assert!(resolve(d.path(), "").is_ok());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", d.path().join("link")).unwrap();
            assert!(resolve(d.path(), "link/hosts").is_err());
        }
    }

    #[test]
    fn new_spreadsheet_is_an_empty_table() {
        let d = ws();
        assert_eq!(
            create_spreadsheet(d.path(), "work").unwrap(),
            "work/Spreadsheet.md"
        );
        let second = create_spreadsheet(d.path(), "work").unwrap();
        assert_eq!(second, "work/Spreadsheet_2.md");
        let text = std::fs::read_to_string(d.path().join(second)).unwrap();
        let tables = nodio_core::tables::find_tables(&text);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].rows, [["", "", ""]]);
    }

    #[test]
    fn new_presentation_is_named_after_its_title_once_it_has_one() {
        let d = ws();
        assert_eq!(
            create_presentation(d.path(), "work").unwrap(),
            "work/Slides.md"
        );
        let second = create_presentation(d.path(), "work").unwrap();
        assert_eq!(second, "work/Slides_2.md");
        let text = std::fs::read_to_string(d.path().join(&second)).unwrap();
        assert!(text.starts_with("---\nview: slides\n---\n"));
        let titled = text.replace("# \n", "# Q4 review\n");
        assert_eq!(
            rename_from_title(d.path(), &second, &titled, Some(&text)).unwrap(),
            Some("work/Q4_review.md".into())
        );
    }

    #[test]
    fn create_and_rename_from_title() {
        let d = ws();
        let a = create_note(d.path(), "", "# ").unwrap();
        let b = create_note(d.path(), "", "# ").unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("Untitled.md", "Untitled 2.md"));
        let new = rename_from_title(d.path(), &a, "# Trip: Lisbon\n", None).unwrap();
        assert_eq!(new.as_deref(), Some("Trip_Lisbon.md"));
        // Without the previous text a named note keeps its name.
        assert_eq!(
            rename_from_title(d.path(), "Trip_Lisbon.md", "# Other\n", None).unwrap(),
            None
        );
        // Its file name follows the title it had: renamed along with it.
        assert_eq!(
            rename_from_title(
                d.path(),
                "Trip_Lisbon.md",
                "# Other trip\n",
                Some("# Trip: Lisbon\n")
            )
            .unwrap()
            .as_deref(),
            Some("Other_trip.md")
        );
        // A file name that does not follow its title stays.
        std::fs::write(d.path().join("README.md"), "# nodio\n").unwrap();
        assert_eq!(
            rename_from_title(d.path(), "README.md", "# nodio app\n", Some("# nodio\n")).unwrap(),
            None
        );
        assert_eq!(
            rename_from_title(d.path(), &b, "no heading", None).unwrap(),
            None
        );
        // Taken names get a `_2` suffix.
        let c = create_note(d.path(), "", "# ").unwrap();
        assert_eq!(
            rename_from_title(d.path(), &c, "# Other trip\n", None)
                .unwrap()
                .as_deref(),
            Some("Other_trip_2.md")
        );
        // A daily note keeps its dated name when its heading is edited.
        std::fs::write(d.path().join("2026-12-08.md"), "# 2026-12-08\n").unwrap();
        assert_eq!(
            rename_from_title(
                d.path(),
                "2026-12-08.md",
                "# 2026-12-08 Tuesday\n",
                Some("# 2026-12-08\n")
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn rename_never_overwrites() {
        let d = ws();
        std::fs::write(d.path().join("a.md"), "a").unwrap();
        std::fs::write(d.path().join("b.md"), "b").unwrap();
        assert!(rename(d.path(), "a.md", "b").is_err());
        assert_eq!(rename(d.path(), "a.md", "c").unwrap(), "c.md");
        assert_eq!(rename(d.path(), "c.md", "C").unwrap(), "C.md");
    }

    #[test]
    fn move_takes_images_along() {
        let d = ws();
        let r = d.path();
        std::fs::write(r.join("trips/L.md"), "![a](.img/a.png)\n![s](.img/s.png)\n").unwrap();
        std::fs::write(r.join("trips/O.md"), "![s](.img/s.png)\n").unwrap();
        std::fs::write(r.join("trips/.img/a.png"), "A").unwrap();
        std::fs::write(r.join("trips/.img/s.png"), "S").unwrap();
        let shared = |p: &str| p == "trips/.img/s.png";
        let new = move_entry(r, "trips/L.md", "work", &shared).unwrap();
        assert_eq!(new, "work/L.md");
        assert!(!r.join("trips/L.md").exists());
        assert!(r.join("work/.img/a.png").exists());
        assert!(!r.join("trips/.img/a.png").exists());
        assert!(r.join("work/.img/s.png").exists());
        assert!(
            r.join("trips/.img/s.png").exists(),
            "shared image is copied, not moved"
        );
        assert_eq!(
            std::fs::read_to_string(r.join("work/L.md")).unwrap(),
            "![a](.img/a.png)\n![s](.img/s.png)\n"
        );
    }

    #[test]
    fn move_renames_on_conflict() {
        let d = ws();
        let r = d.path();
        std::fs::write(r.join("trips/L.md"), "![a](.img/a.png)").unwrap();
        std::fs::write(r.join("trips/.img/a.png"), "A").unwrap();
        std::fs::create_dir_all(r.join("work/.img")).unwrap();
        std::fs::write(r.join("work/.img/a.png"), "other").unwrap();
        std::fs::write(r.join("work/L.md"), "x").unwrap();
        let new = move_entry(r, "trips/L.md", "work", &|_| false).unwrap();
        assert_eq!(new, "work/L 2.md");
        assert_eq!(
            std::fs::read_to_string(r.join("work/L 2.md")).unwrap(),
            "![a](.img/a-2.png)"
        );
    }

    #[test]
    fn folder_cannot_move_into_itself() {
        let d = ws();
        std::fs::create_dir_all(d.path().join("trips/sub")).unwrap();
        assert!(move_entry(d.path(), "trips", "trips/sub", &|_| false).is_err());
    }

    #[test]
    fn image_import_names() {
        let d = ws();
        std::fs::write(d.path().join("trips/Lisbon Trip.md"), "").unwrap();
        let a = import_image_bytes(d.path(), "trips/Lisbon Trip.md", b"x", "PNG").unwrap();
        let b = import_image_bytes(d.path(), "trips/Lisbon Trip.md", b"y", "png").unwrap();
        assert!(a.starts_with(".img/lisbon-trip-2"), "{a}");
        assert_ne!(a, b);
        assert!(import_image_bytes(d.path(), "trips/Lisbon Trip.md", b"x", "exe").is_err());
    }

    #[test]
    fn atomic_write_replaces() {
        let d = ws();
        let p = d.path().join("x.md");
        write_atomic(&p, b"1").unwrap();
        write_atomic(&p, b"2").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "2");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 3);
    }
}
