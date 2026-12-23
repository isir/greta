//! What `run.sh` and `run.bat` decide before starting Java: which configuration, which Java, and the warnings they
//! print.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The `bin/` directory of a Greta checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Absolute path of `bin/`.
    pub bin: PathBuf,
}

impl Layout {
    /// `bin/Configurations/Minimal`, where the aliases live.
    pub fn minimal(&self) -> PathBuf {
        self.bin.join("Configurations").join("Minimal")
    }

    /// The aliases (`bin/Configurations/Minimal/*.xml` without `.xml`), in the order the shell lists them.
    pub fn aliases(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.minimal())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_file())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".xml"))
            .collect();
        names.sort(); // byte order of the full names, as the shell glob: "a-b.xml" before "a.xml"
        names
            .into_iter()
            .map(|name| name.trim_end_matches(".xml").to_string())
            .collect()
    }

    /// The configuration file `arg` names, tried in the scripts' order: the alias
    /// `bin/Configurations/Minimal/<arg>.xml`, then `bin/<arg>`, then `<arg>` itself (relative to `cwd`). Only files
    /// count. The result is absolute.
    pub fn resolve(&self, arg: &str, cwd: &Path) -> Option<PathBuf> {
        let given = Path::new(arg);
        [
            self.minimal().join(format!("{arg}.xml")),
            self.bin.join(arg),
            if given.is_absolute() {
                given.to_path_buf()
            } else {
                cwd.join(given)
            },
        ]
        .into_iter()
        .find(|candidate| candidate.is_file())
        .and_then(|found| std::path::absolute(found).ok())
    }

    /// The usage text, aliases included, as `run.sh` prints it.
    pub fn usage(&self, program: &str) -> String {
        let mut text =
            format!("Usage: {program} <alias> | {program} <config.xml>\n\nAvailable aliases:\n");
        for alias in self.aliases() {
            text.push_str(&format!("  {alias}\n"));
        }
        text
    }
}

/// The `bin/` directory of the Greta checkout that contains `start`: the first of `start` and its parents holding
/// `bin/Modular.xml`.
pub fn find_bin(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join("bin"))
        .find(|bin| bin.join("Modular.xml").is_file())
}

/// `$JAVA_HOME/bin/java` (`java.exe` on Windows) when `JAVA_HOME` is set and not empty, else `java` from the PATH.
pub fn java_program(java_home: Option<&OsStr>) -> PathBuf {
    match java_home {
        Some(home) if !home.is_empty() => {
            let exe = if cfg!(windows) { "java.exe" } else { "java" };
            Path::new(home).join("bin").join(exe)
        }
        _ => PathBuf::from("java"),
    }
}

/// The warning printed when `java -version` does not report 1.8, or `None` for a Java 8.
pub fn java_warning(version_output: &str) -> Option<String> {
    if version_output.contains("version \"1.8.") {
        return None;
    }
    let in_use: String = version_output
        .lines()
        .filter(|line| line.to_lowercase().contains("version"))
        .map(|line| format!("{line}\n"))
        .collect();
    Some(format!(
        "Warning: Greta targets JDK 8. Java in use:\n{in_use}Point JAVA_HOME to a JDK 8 (see BUILD.md).\n"
    ))
}

/// The warning printed when `uv` is not on the PATH.
pub const UV_WARNING: &str =
    "Warning: uv not found on the PATH (AzureTTS will not work). See BUILD.md.\n";

/// Whether an executable named `uv` (`uv.exe` on Windows) is in one of the directories of `path` (the `PATH`
/// variable).
pub fn uv_on_path(path: Option<&OsStr>) -> bool {
    let exe = if cfg!(windows) { "uv.exe" } else { "uv" };
    path.is_some_and(|path| std::env::split_paths(path).any(|dir| dir.join(exe).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A fresh directory under the system temporary directory, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "greta-launcher-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn file(&self, rel: &str) -> PathBuf {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "<modulated/>").unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn layout(root: &TempDir) -> Layout {
        Layout {
            bin: root.0.join("bin"),
        }
    }

    #[test]
    fn aliases_are_listed_in_the_shell_glob_order() {
        let root = TempDir::new("aliases");
        for name in [
            "minimal-visual.xml",
            "minimal-headless.xml",
            "minimal-headless-activemq.xml",
            "minimal-visual-activemq.xml",
            "deterministic.ini",
        ] {
            root.file(&format!("bin/Configurations/Minimal/{name}"));
        }
        assert_eq!(
            layout(&root).aliases(),
            [
                "minimal-headless-activemq",
                "minimal-headless",
                "minimal-visual-activemq",
                "minimal-visual"
            ]
        );
    }

    #[test]
    fn usage_lists_the_aliases_like_run_sh() {
        let root = TempDir::new("usage");
        root.file("bin/Configurations/Minimal/b.xml");
        root.file("bin/Configurations/Minimal/a.xml");
        assert_eq!(
            layout(&root).usage("greta-launcher"),
            "Usage: greta-launcher <alias> | greta-launcher <config.xml>\n\nAvailable aliases:\n  a\n  b\n"
        );
    }

    #[test]
    fn resolves_an_alias_first() {
        let root = TempDir::new("alias");
        let alias = root.file("bin/Configurations/Minimal/a.xml");
        root.file("bin/a");
        assert_eq!(layout(&root).resolve("a", &root.0), Some(alias));
    }

    #[test]
    fn resolves_a_path_relative_to_bin_then_to_the_working_directory() {
        let root = TempDir::new("paths");
        let in_bin = root.file("bin/Configurations/Greta/x.xml");
        let elsewhere = root.file("work/y.xml");
        let l = layout(&root);
        assert_eq!(
            l.resolve("Configurations/Greta/x.xml", &root.0),
            Some(in_bin)
        );
        assert_eq!(
            l.resolve("y.xml", &root.0.join("work")),
            Some(elsewhere.clone())
        );
        assert_eq!(
            l.resolve(elsewhere.to_str().unwrap(), Path::new("/")),
            Some(elsewhere)
        );
    }

    #[test]
    fn a_relative_path_is_made_absolute() {
        let root = TempDir::new("absolute");
        root.file("work/sub/z.xml");
        let resolved = layout(&root)
            .resolve("sub/../sub/z.xml", &root.0.join("work"))
            .unwrap();
        assert!(resolved.is_absolute());
        assert!(resolved.is_file());
    }

    #[test]
    fn unknown_names_and_directories_resolve_to_nothing() {
        let root = TempDir::new("unknown");
        root.file("bin/Configurations/Minimal/a.xml");
        let l = layout(&root);
        assert_eq!(l.resolve("nope", &root.0), None);
        assert_eq!(l.resolve("Configurations", &root.0), None);
    }

    #[test]
    fn finds_bin_from_any_folder_of_the_checkout() {
        let root = TempDir::new("findbin");
        root.file("bin/Modular.xml");
        let deep = root.0.join("rust").join("target").join("debug");
        fs::create_dir_all(&deep).unwrap();
        assert_eq!(find_bin(&deep), Some(root.0.join("bin")));
        assert_eq!(find_bin(&root.0), Some(root.0.join("bin")));
    }

    #[test]
    fn finds_no_bin_outside_a_checkout() {
        let root = TempDir::new("nobin");
        root.file("bin/other.xml");
        assert_eq!(find_bin(&root.0.join("bin")), None);
    }

    #[test]
    fn java_comes_from_java_home_when_set() {
        let exe = if cfg!(windows) { "java.exe" } else { "java" };
        assert_eq!(
            java_program(Some(OsStr::new("/opt/jdk8"))),
            Path::new("/opt/jdk8").join("bin").join(exe)
        );
        assert_eq!(java_program(None), PathBuf::from("java"));
        assert_eq!(java_program(Some(OsStr::new(""))), PathBuf::from("java"));
    }

    #[test]
    fn no_warning_for_java_8() {
        let corretto = "openjdk version \"1.8.0_514\"\nOpenJDK Runtime Environment Corretto-8.514.01.1 (build 1.8.0_514-b01)\nOpenJDK 64-Bit Server VM Corretto-8.514.01.1 (build 25.514-b01, mixed mode)\n";
        assert_eq!(java_warning(corretto), None);
    }

    #[test]
    fn warning_names_the_java_in_use() {
        let homebrew = "openjdk version \"27.0.1.1\" 2026-10-24\nOpenJDK Runtime Environment Homebrew (build 27.0.1.1)\nOpenJDK 64-Bit Server VM Homebrew (build 27.0.1.1, mixed mode, sharing)\n";
        assert_eq!(
            java_warning(homebrew).unwrap(),
            "Warning: Greta targets JDK 8. Java in use:\nopenjdk version \"27.0.1.1\" 2026-10-24\nPoint JAVA_HOME to a JDK 8 (see BUILD.md).\n"
        );
        assert!(java_warning("").is_some(), "no Java output is not Java 8");
    }

    #[test]
    fn finds_uv_in_one_of_the_path_directories() {
        let root = TempDir::new("uv");
        let exe = if cfg!(windows) { "uv.exe" } else { "uv" };
        root.file(&format!("tools/{exe}"));
        let path = std::env::join_paths([root.0.join("empty"), root.0.join("tools")]).unwrap();
        assert!(uv_on_path(Some(&path)));
        let without = std::env::join_paths([root.0.join("empty")]).unwrap();
        assert!(!uv_on_path(Some(&without)));
        assert!(!uv_on_path(None));
    }
}
