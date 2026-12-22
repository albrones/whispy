//! The user's corrections on disk: `~/.config/whispy/dictionary.json`, a list of
//! `{"heard": …, "written": …}`. Its own file, not a key of `config.json`: the
//! docs' configuration builder writes that one whole.
//!
//! Every change re-reads the file first, so a line added by hand is kept, and a
//! file that cannot be read is never written over. Nothing it holds is logged.

use std::fs;
use std::path::{Path, PathBuf};

use whispy_core::json::{parse_json, Json};
use whispy_core::Dictionary;

use crate::settings;

/// Next to the settings.
pub fn default_path() -> Option<PathBuf> {
    Some(settings::default_path()?.with_file_name("dictionary.json"))
}

/// The corrections in `path`; none when the file does not exist.
pub fn load(path: &Path) -> Result<Dictionary, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Dictionary::default())
        }
        Err(error) => return Err(format!("{} could not be read ({error})", path.display())),
    };
    let malformed = || {
        format!(
            "{} is not a list of {{\"heard\", \"written\"}}",
            path.display()
        )
    };
    // The parser's own error is left out: it may quote the file.
    let Ok(Json::List(items)) = parse_json(&text) else {
        return Err(malformed());
    };
    let mut dictionary = Dictionary::default();
    for item in &items {
        let side = |key| item.get(key).and_then(Json::text).ok_or_else(malformed);
        dictionary.add(side("heard")?, side("written")?);
    }
    Ok(dictionary)
}

/// Makes `change` to the corrections in `path` and gives them back as saved.
pub fn update(path: &Path, change: impl FnOnce(&mut Dictionary)) -> Result<Dictionary, String> {
    let mut dictionary = load(path)?;
    change(&mut dictionary);
    let items = dictionary
        .entries()
        .iter()
        .map(|entry| {
            Json::Object(vec![
                ("heard".to_string(), Json::Text(entry.heard.clone())),
                ("written".to_string(), Json::Text(entry.written.clone())),
            ])
        })
        .collect();
    settings::write_json(path, &Json::List(items))?;
    Ok(dictionary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("whispy2-dictionary-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        directory.join("dictionary.json")
    }

    #[test]
    fn a_correction_survives_a_restart_until_it_is_removed() {
        let path = scratch("restart");
        assert_eq!(load(&path), Ok(Dictionary::default()));
        update(&path, |d| {
            d.add("cloud code", "Claude Code");
        })
        .unwrap();
        let saved = update(&path, |d| {
            d.add("omlet", "Omelette « maison »");
        })
        .unwrap();
        assert_eq!(saved.entries().len(), 2);
        // A restart reads the file again.
        assert_eq!(load(&path), Ok(saved));
        update(&path, |d| {
            d.remove("cloud code");
        })
        .unwrap();
        let left = load(&path).unwrap();
        assert_eq!(left.entries().len(), 1);
        assert_eq!(
            left.apply("cloud code, omlet"),
            "cloud code, Omelette « maison »"
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_reads_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let path = scratch("mode");
        update(&path, |d| {
            d.add("omlet", "Omelette");
        })
        .unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_as_it_is_and_never_quoted() {
        let path = scratch("broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for broken in [r#"[{"heard": "omlet""#, r#"{"omlet": 1}"#, r#"["omlet"]"#] {
            fs::write(&path, broken).unwrap();
            let error = update(&path, |d| {
                d.add("a", "b");
            })
            .unwrap_err();
            assert!(!error.contains("omlet"), "{error}");
            assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        }
    }
}
