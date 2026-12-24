//! Why the microphone may be out of reach: Whispy records through ALSA's default
//! device. Where PipeWire runs the sound, it holds the card, and that default is
//! still the card itself unless the package `pipewire-alsa` points it at
//! PipeWire. The installers check the same (`scripts/bootstrap.sh`,
//! `packaging/linux/reinstall.sh`).

use std::path::{Path, PathBuf};

/// PipeWire runs the sound and ALSA's default device does not go through it.
pub fn lacks_pipewire_alsa() -> bool {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let runs_pipewire = var("XDG_RUNTIME_DIR").is_some_and(|dir| dir.join("pipewire-0").exists());
    runs_pipewire
        && !Path::new("/usr/bin/pulseaudio").exists()
        && !sets_a_default(&configuration(
            Path::new("/etc/alsa/conf.d"),
            &[
                PathBuf::from("/etc/asound.conf"),
                var("HOME").unwrap_or_default().join(".asoundrc"),
            ],
        ))
}

/// The text of ALSA's configuration: the `.conf` files of `directory`, then
/// `files`. What cannot be read counts for nothing, as for ALSA.
fn configuration(directory: &Path, files: &[PathBuf]) -> String {
    let listed = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "conf")
        });
    listed
        .chain(files.iter().cloned())
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Does `configuration` choose the default device (`pcm.!default`, `pcm.default`)?
fn sets_a_default(configuration: &str) -> bool {
    configuration
        .lines()
        .filter_map(|line| line.split('#').next())
        .any(|line| line.contains("pcm.!default") || line.contains("pcm.default"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::testing::temp_dir;

    #[test]
    fn the_plugin_is_there_when_it_sets_the_default_device() {
        let directory = temp_dir("alsa-conf");
        std::fs::create_dir_all(&directory).unwrap();
        let has_default = || sets_a_default(&configuration(&directory, &[]));
        // What pipewire-audio ships alone: a device, not the default.
        std::fs::write(directory.join("50-pipewire.conf"), "pcm.pipewire {\n}\n").unwrap();
        std::fs::write(directory.join("99.conf.example"), "pcm.!default {\n}\n").unwrap();
        std::fs::write(directory.join("90-off.conf"), "# pcm.!default {\n").unwrap();
        assert!(!has_default());
        // What pipewire-alsa adds.
        std::fs::write(
            directory.join("99-pipewire-default.conf"),
            "pcm.!default {\n    type pipewire\n}\n",
        )
        .unwrap();
        assert!(has_default());
    }
}
