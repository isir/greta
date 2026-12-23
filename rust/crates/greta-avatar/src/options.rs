//! The options of the program.

use std::path::PathBuf;

use crate::characters::{NAMES, find};

pub const USAGE: &str = "\
usage: greta-avatar [--character camille] [--host localhost] [--port 61613] [--listen 9913] [--greta <checkout>]
       greta-avatar convert <character>... | --all [--greta <checkout>]

Tells a window in Godot (renderer/godot/) how the agent moves and what she says:
  --character  whom the window shows (default: camille, as in greta-core): the ASPECT of the character's file
  --host       the computer that greta-core or Java's Greta runs on (default: this one)
  --port       the port of its broker (default: 61613)
  --listen     the port that windows connect to, from this computer only (default: 9913); 0 for any free one

  convert      makes the characters' files for the window, in renderer/characters/, from those of the Ogre player.
               They are for this computer only: do not pass them on.
      --all    all nine of them

  --greta      a Greta checkout, or a folder in one (default: the current folder)";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// A Greta checkout, or a folder in one.
    pub greta: PathBuf,
    pub task: Task,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    Convert { characters: Vec<&'static str> },
    Show(Show),
}

/// What the bridge stands between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Show {
    pub character: &'static str,
    /// Where the core's broker is.
    pub host: String,
    pub port: u16,
    /// The port for windows.
    pub listen: u16,
}

impl Options {
    /// The options in `args`, without the program's name.
    pub fn read(args: impl Iterator<Item = String>) -> Result<Options, String> {
        let mut args = args.peekable();
        if args.next_if_eq("convert").is_some() {
            return convert(args);
        }
        let mut greta = PathBuf::from(".");
        let mut show = Show {
            character: "camille",
            host: "localhost".into(),
            port: 61613,
            listen: 9913,
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--greta" => greta = value()?.into(),
                "--character" => show.character = find(&value()?)?,
                "--host" => show.host = value()?,
                "--port" => show.port = port(&arg, &value()?)?,
                "--listen" => show.listen = port(&arg, &value()?)?,
                _ => return Err(format!("unknown argument {arg:?}")),
            }
        }
        let task = Task::Show(show);
        Ok(Options { greta, task })
    }
}

fn convert(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut greta = PathBuf::from(".");
    let mut characters = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--greta" => greta = args.next().ok_or("--greta needs a value")?.into(),
            "--all" => characters.extend(NAMES),
            option if option.starts_with('-') => {
                return Err(format!("unknown argument {option:?}"));
            }
            name => characters.push(find(name)?),
        }
    }
    if characters.is_empty() {
        return Err("convert needs the name of a character, or --all".into());
    }
    let mut seen = Vec::new();
    characters.retain(|name| {
        let new = !seen.contains(name);
        seen.push(*name);
        new
    });
    let task = Task::Convert { characters };
    Ok(Options { greta, task })
}

fn port(option: &str, text: &str) -> Result<u16, String> {
    text.parse()
        .map_err(|_| format!("{option} needs a port, not {text:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Options, String> {
        Options::read(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn reads_what_to_convert() {
        let convert = |greta: &str, characters: &[&'static str]| {
            Ok(Options {
                greta: greta.into(),
                task: Task::Convert {
                    characters: characters.to_vec(),
                },
            })
        };
        let two = ["convert", "Lena", "--greta", "/g", "tom", "lena"];
        assert_eq!(read(&two), convert("/g", &["lena", "tom"]));
        assert_eq!(read(&["convert", "--all"]), convert(".", &NAMES));
        assert_eq!(read(&["convert", "tom", "--all"]).unwrap().task, {
            let mut characters = vec!["tom"];
            characters.extend(NAMES.into_iter().filter(|name| *name != "tom"));
            Task::Convert { characters }
        });
    }

    #[test]
    fn reads_what_to_show() {
        let show = |character, host: &str, port, listen| {
            Task::Show(Show {
                character,
                host: host.into(),
                port,
                listen,
            })
        };
        let usual = read(&[]).unwrap();
        assert_eq!(usual.greta, PathBuf::from("."));
        assert_eq!(usual.task, show("camille", "localhost", 61613, 9913));
        let all = "--character LENA --host h --port 1 --listen 0 --greta /g";
        let all = read(&all.split(' ').collect::<Vec<_>>()).unwrap();
        assert_eq!(all.greta, PathBuf::from("/g"));
        assert_eq!(all.task, show("lena", "h", 1, 0));
    }

    #[test]
    fn says_what_is_wrong() {
        for (args, why) in [
            (&["convert"][..], "--all"),
            (&["convert", "greta"], "\"greta\""),
            (&["convert", "--greta"], "--greta needs a value"),
            (&["convert", "--port", "1"], "\"--port\""),
            (&["lena"], "\"lena\""),
            (&["--all"], "\"--all\""),
            (&["--character", "greta"], "\"greta\""),
            (&["--host"], "--host needs a value"),
            (&["--port", "x"], "--port needs a port"),
            (&["--listen", "65536"], "--listen needs a port"),
        ] {
            let error = read(args).unwrap_err();
            assert!(error.contains(why), "{args:?}: {error}");
        }
    }
}
