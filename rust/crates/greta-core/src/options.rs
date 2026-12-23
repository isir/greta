//! The options of the program.

use std::path::PathBuf;

use greta_bus::broker::Listen;

use crate::character::Language;
use crate::ways::counsellor::Settings;
use crate::ways::modiff::UNITS;

/// Camille, as `Configurations/Minimal/deterministic.ini` sets her.
const CHARACTER: &str = "Common/Data/characters/Camille_deterministic.ini";

pub const USAGE: &str = "\
usage: greta-core [--greta <checkout>] [--character <file>] [--port 61613] [--listen <address>]
                  [the ways in]
       greta-core --shadow [--host localhost] [--port 61613] [--greta <checkout>] [--character <file>]

  --greta      a Greta checkout, or a folder in one (default: the current folder)
  --character  the character's file, relative to bin/ (default: Camille, as in the tests)
  --port       the port that clients connect to, or Greta's with --shadow; 0 for any free one
  --listen     an address of this machine for clients on others too, 0.0.0.0 for all of them (default: this machine
               only). There is no password: whoever reaches the port can make the agent speak.
  --shadow     beside a Java Greta: hears what is sent to it, answers on the greta.shadow. topics

The ways in, each off unless it is asked for:
  --modiff-vq[=5561]  the listening face of the model MODIFF_VQ, which connects to this port
      --units 1,2,4   only these action units of it (default: all 17)
  --openface[=localhost:5000]
                      what OpenFace sees, for the models that listen
      --pass-on <host:port>
                      where such a model waits for it, once for each of them (default: localhost:5963)
  --turn-manager[=5961,5960]
                      nods, \"oui\" and turn shifts: the model Sam VAP connects to these two ports
  --counsellor[=4000]
                      the answers of the counsellor. The core starts its script, with the Python that the variable
                      GRETA_COUNSELLOR names. What the user says goes to a language model.
      --theme Drinking|Smoking|Sport
      --user-type Resistant|Hesitant|Open
      --condition Baseline|RL
      --system-prompt <text>
                      the settings of Java's window (default: the first ones)
  --deepgram[=4040]   with --counsellor: what the user says, from the microphone. The core starts its script, with the
                      Python that the variable GRETA_DEEPGRAM names. The user's voice goes to the service.
      --listen-automatically
                      at once, and again after each answer (default: only when it is asked for)
  --language EN|FR    of those that talk (default: that of the character's voice)
  --microsaccades     small movements of the eyes, all the time";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// A Greta checkout, or a folder in one.
    pub greta: PathBuf,
    /// The character's file, relative to `bin/` as Java's.
    pub character: PathBuf,
    pub port: u16,
    pub place: Place,
    pub ways: Asked,
}

/// The ways in that are asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Asked {
    pub modiff_vq: Option<ModiffVq>,
    pub openface: Option<OpenFace>,
    pub turn_manager: Option<TurnManager>,
    pub counsellor: Option<Counsellor>,
    pub deepgram: Option<DeepGram>,
    /// Else that of the character.
    pub language: Option<Language>,
    /// Small movements of her eyes, all the time.
    pub microsaccades: bool,
}

/// The listening face of MODIFF_VQ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModiffVq {
    /// The port that the model connects to; 0 for any free one.
    pub port: u16,
    /// The action units that move her face, of [`UNITS`].
    pub units: Vec<usize>,
}

/// Where the core finds its clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// On a broker of its own, instead of Java's Greta.
    Alone { listen: Listen },
    /// On the broker of a Greta that runs, where it publishes beside it.
    Shadow { host: String },
}

/// What OpenFace sees, passed on to the models that listen. Each place is `host:port`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFace {
    pub from: String,
    pub to: Vec<String>,
}

/// The ports that Sam VAP connects to; 0 for any free one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnManager {
    /// For its words.
    pub words: u16,
    /// Where it could hear whether she speaks.
    pub speaks: u16,
}

/// The answers of the counsellor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counsellor {
    /// The port that its script connects to; 0 for any free one.
    pub port: u16,
    pub settings: Settings,
}

/// What the user says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepGram {
    /// The port that its script connects to; 0 for any free one.
    pub port: u16,
    /// Whether it listens without being asked.
    pub automatic: bool,
}

impl Options {
    /// The options in `args`, without the program's name.
    pub fn read(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
        let mut options = Options {
            greta: ".".into(),
            character: CHARACTER.into(),
            port: 61613,
            place: Place::Alone {
                listen: Listen::ThisMachine,
            },
            ways: Asked::default(),
        };
        let (mut shadow, mut host, mut listen) = (false, None, None);
        let (mut modiff_vq, mut units) = (None, None);
        let (mut openface, mut pass_on) = (None, Vec::new());
        let (mut counsellor, mut settings, mut set) = (None, Settings::default(), None);
        let (mut deepgram, mut automatic) = (None, false);
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            let bad = |text: &str| format!("bad {arg} {text:?}");
            match arg.as_str() {
                "--greta" => options.greta = value()?.into(),
                "--character" => options.character = value()?.into(),
                "--port" => {
                    let text = value()?;
                    options.port = text.parse().map_err(|_| bad(&text))?;
                }
                "--listen" => {
                    let text = value()?;
                    listen = Some(Listen::Address(text.parse().map_err(|_| bad(&text))?));
                }
                "--shadow" => shadow = true,
                "--listen-automatically" => automatic = true,
                "--microsaccades" => options.ways.microsaccades = true,
                "--host" => host = Some(value()?),
                "--language" => {
                    let text = value()?;
                    options.ways.language = Some(match text.to_uppercase().as_str() {
                        "EN" => Language::En,
                        "FR" => Language::Fr,
                        _ => return Err(bad(&text)),
                    });
                }
                "--theme" | "--user-type" | "--condition" | "--system-prompt" => {
                    let text = value()?;
                    let (setting, known) = match arg.as_str() {
                        "--theme" => (&mut settings.theme, &Settings::THEMES[..]),
                        "--user-type" => (&mut settings.user_type, &Settings::USER_TYPES[..]),
                        "--condition" => (&mut settings.condition, &Settings::CONDITIONS[..]),
                        _ => (&mut settings.system_prompt, &[][..]),
                    };
                    let chosen = known.iter().find(|one| one.eq_ignore_ascii_case(&text));
                    *setting = match chosen {
                        Some(one) => one.to_string(),
                        None if known.is_empty() => text,
                        None => return Err(format!("{}: one of {}", bad(&text), known.join(", "))),
                    };
                    set = Some(arg);
                }
                "--units" => units = Some(read_units(&value()?)?),
                "--pass-on" => {
                    let text = value()?;
                    pass_on.push(read_place(&text).ok_or_else(|| bad(&text))?);
                }
                _ => {
                    let (way, place) = match arg.split_once('=') {
                        Some((way, place)) => (way, Some(place)),
                        None => (&*arg, None),
                    };
                    let bad = || format!("bad argument {arg:?}");
                    match way {
                        "--modiff-vq" => {
                            let port = place.unwrap_or("5561").parse();
                            modiff_vq = Some(port.map_err(|_| bad())?);
                        }
                        "--openface" => {
                            let from = read_place(place.unwrap_or("localhost:5000"));
                            openface = Some(from.ok_or_else(bad)?);
                        }
                        "--turn-manager" => {
                            let ports = read_two_ports(place.unwrap_or("5961,5960"));
                            let (words, speaks) = ports.ok_or_else(bad)?;
                            options.ways.turn_manager = Some(TurnManager { words, speaks });
                        }
                        "--counsellor" => {
                            let port: u16 = place.unwrap_or("4000").parse().map_err(|_| bad())?;
                            counsellor = Some(port);
                        }
                        "--deepgram" => {
                            let port: u16 = place.unwrap_or("4040").parse().map_err(|_| bad())?;
                            deepgram = Some(port);
                        }
                        _ => return Err(format!("unknown argument {arg:?}")),
                    }
                }
            }
        }
        if pass_on.is_empty() {
            pass_on.push("localhost:5963".into());
        } else if openface.is_none() {
            return Err("--pass-on goes with --openface".into());
        }
        options.ways.openface = openface.map(|from| OpenFace { from, to: pass_on });
        options.ways.modiff_vq = match (modiff_vq, units) {
            (Some(port), units) => Some(ModiffVq {
                port,
                units: units.unwrap_or(UNITS.to_vec()),
            }),
            (None, Some(_)) => return Err("--units goes with --modiff-vq".into()),
            (None, None) => None,
        };
        options.ways.counsellor = match (counsellor, set) {
            (Some(port), _) => Some(Counsellor { port, settings }),
            (None, Some(set)) => return Err(format!("{set} goes with --counsellor")),
            (None, None) => None,
        };
        options.ways.deepgram = match deepgram {
            Some(_) if counsellor.is_none() => {
                return Err("--deepgram goes with --counsellor".into());
            }
            Some(port) => Some(DeepGram { port, automatic }),
            None if automatic => return Err("--listen-automatically goes with --deepgram".into()),
            None => None,
        };
        let asked = &options.ways;
        let talks = asked.turn_manager.is_some() || asked.counsellor.is_some();
        if asked.language.is_some() && !talks {
            return Err("--language goes with --turn-manager or --counsellor".into());
        }
        for (way, asked) in [
            ("--modiff-vq", asked.modiff_vq.is_some()),
            ("--openface", asked.openface.is_some()),
            ("--turn-manager", asked.turn_manager.is_some()),
            ("--counsellor", asked.counsellor.is_some()),
            ("--microsaccades", asked.microsaccades),
        ] {
            if shadow && asked {
                return Err(format!("{way} does not go with --shadow"));
            }
        }
        options.place = match (shadow, host, listen) {
            (false, None, listen) => Place::Alone {
                listen: listen.unwrap_or(Listen::ThisMachine),
            },
            (true, host, None) => Place::Shadow {
                host: host.unwrap_or("localhost".into()),
            },
            (false, Some(_), _) => return Err("--host goes with --shadow".into()),
            (true, _, Some(_)) => return Err("--listen does not go with --shadow".into()),
        };
        Ok(options)
    }
}

/// `host:port`.
fn read_place(text: &str) -> Option<String> {
    let (host, port) = text.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    (!host.is_empty() && port != 0).then(|| text.to_string())
}

fn read_two_ports(text: &str) -> Option<(u16, u16)> {
    let (one, other) = text.split_once(',')?;
    Some((one.parse().ok()?, other.parse().ok()?))
}

/// Action units of MODIFF_VQ, with commas.
fn read_units(text: &str) -> Result<Vec<usize>, String> {
    let units = text.split(',').map(|unit| unit.trim().parse().ok());
    let known = |unit: &usize| UNITS.contains(unit);
    let units: Option<Vec<usize>> = units.map(|unit| unit.filter(known)).collect();
    units.ok_or_else(|| {
        let all = UNITS.map(|unit| unit.to_string()).join(",");
        format!("bad --units {text:?}: the model has {all}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Options, String> {
        Options::read(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn alone_on_this_machine_by_default() {
        let expected = Options {
            greta: ".".into(),
            character: "Common/Data/characters/Camille_deterministic.ini".into(),
            port: 61613,
            place: Place::Alone {
                listen: Listen::ThisMachine,
            },
            ways: Asked::default(),
        };
        assert_eq!(expected.ways.modiff_vq, None);
        assert_eq!(read(&[]), Ok(expected));
    }

    #[test]
    fn reads_its_options() {
        let args = "--greta /g --character c.ini --port 0 --listen 0.0.0.0";
        let args: Vec<&str> = args.split(' ').collect();
        let expected = Options {
            greta: "/g".into(),
            character: "c.ini".into(),
            port: 0,
            place: Place::Alone {
                listen: Listen::Address([0, 0, 0, 0].into()),
            },
            ways: Asked::default(),
        };
        assert_eq!(read(&args), Ok(expected));
        let place = |args: &[&str]| read(args).unwrap().place;
        let shadow = |host: &str| Place::Shadow { host: host.into() };
        assert_eq!(place(&["--shadow"]), shadow("localhost"));
        assert_eq!(place(&["--shadow", "--host", "h"]), shadow("h"));
        assert_eq!(place(&["--host", "h", "--shadow"]), shadow("h"));
    }

    #[test]
    fn a_way_in_is_asked_for_by_its_name() {
        let model = |args: &[&str]| read(args).unwrap().ways.modiff_vq.unwrap();
        let every = |port| ModiffVq {
            port,
            units: UNITS.to_vec(),
        };
        assert_eq!(model(&["--modiff-vq"]), every(5561));
        assert_eq!(model(&["--modiff-vq=0"]), every(0));
        assert_eq!(model(&["--modiff-vq=7000", "--port", "0"]), every(7000));
        let some = ModiffVq {
            port: 5561,
            units: vec![4, 1, 45],
        };
        assert_eq!(model(&["--modiff-vq", "--units", "4,1,45"]), some);
        assert_eq!(model(&["--units", "4,1,45", "--modiff-vq"]), some);
    }

    #[test]
    fn openface_is_passed_on_to_any_number_of_models() {
        let relay = |args: &[&str]| read(args).unwrap().ways.openface.unwrap();
        let expected = |from: &str, to: &[&str]| OpenFace {
            from: from.into(),
            to: to.iter().map(|to| to.to_string()).collect(),
        };
        let javas = expected("localhost:5000", &["localhost:5963"]);
        assert_eq!(relay(&["--openface"]), javas);
        let args = [
            "--pass-on",
            "a:1",
            "--openface=cam.lan:7",
            "--pass-on",
            "[::1]:2",
        ];
        assert_eq!(relay(&args), expected("cam.lan:7", &["a:1", "[::1]:2"]));
    }

    #[test]
    fn the_turn_manager_has_two_ports() {
        let turns = |args: &[&str]| read(args).unwrap().ways;
        let expected = |words, speaks| Some(TurnManager { words, speaks });
        let javas = turns(&["--turn-manager"]);
        assert_eq!(
            (javas.turn_manager, javas.language),
            (expected(5961, 5960), None)
        );
        let french = turns(&["--language", "FR", "--turn-manager=7001,7000"]);
        assert_eq!(french.turn_manager, expected(7001, 7000));
        assert_eq!(french.language, Some(Language::Fr));
        let english = turns(&["--turn-manager=0,0", "--language", "en"]);
        assert_eq!(english.language, Some(Language::En));
    }

    #[test]
    fn microsaccades_are_off_by_default() {
        assert!(!read(&[]).unwrap().ways.microsaccades);
        assert!(read(&["--microsaccades"]).unwrap().ways.microsaccades);
    }

    #[test]
    fn the_counsellor_has_its_settings() {
        let counsellor = |args: &[&str]| read(args).unwrap().ways.counsellor.unwrap();
        let settings = |condition: &str, user_type: &str, theme: &str, prompt: &str| Settings {
            condition: condition.into(),
            user_type: user_type.into(),
            theme: theme.into(),
            system_prompt: prompt.into(),
        };
        let javas = Counsellor {
            port: 4000,
            settings: settings("Baseline", "Resistant", "Drinking", ""),
        };
        assert_eq!(counsellor(&["--counsellor"]), javas);
        let args = [
            "--theme",
            "sport",
            "--counsellor=0",
            "--condition",
            "RL",
            "--user-type",
            "Open",
            "--system-prompt",
            "Be kind",
        ];
        let other = Counsellor {
            port: 0,
            settings: settings("RL", "Open", "Sport", "Be kind"),
        };
        assert_eq!(counsellor(&args), other);
        let french = read(&["--counsellor", "--language", "FR"]).unwrap().ways;
        assert_eq!(french.language, Some(Language::Fr));
    }

    #[test]
    fn deepgram_listens_when_it_is_told_to() {
        let deepgram = |args: &[&str]| read(args).unwrap().ways.deepgram.unwrap();
        let javas = DeepGram {
            port: 4040,
            automatic: false,
        };
        assert_eq!(deepgram(&["--deepgram", "--counsellor"]), javas);
        let other = DeepGram {
            port: 0,
            automatic: true,
        };
        let args = ["--listen-automatically", "--counsellor", "--deepgram=0"];
        assert_eq!(deepgram(&args), other);
    }

    #[test]
    fn says_what_is_wrong() {
        for (args, why) in [
            (&["--port", "x"][..], "\"x\""),
            (&["--port", "65536"], "\"65536\""),
            (&["--port"], "--port needs a value"),
            (&["--listen", "here"], "\"here\""),
            (&["--other"], "--other"),
            (&["x"], "\"x\""),
            (&["--host", "h"], "--host goes with --shadow"),
            (
                &["--shadow", "--listen", "::"],
                "--listen does not go with --shadow",
            ),
            (&["--port=1"], "\"--port=1\""),
            (&["--modiff-vq=x"], "\"--modiff-vq=x\""),
            (&["--microsaccades=1"], "\"--microsaccades=1\""),
            (
                &["--shadow", "--microsaccades"],
                "--microsaccades does not go with --shadow",
            ),
            (&["--modiff-vq="], "\"--modiff-vq=\""),
            (&["--units", "1"], "--units goes with --modiff-vq"),
            (&["--modiff-vq", "--units", "1,3"], "\"1,3\""),
            (&["--modiff-vq", "--units", ""], "\"\""),
            (&["--openface=5000"], "\"--openface=5000\""),
            (&["--openface=a:0"], "\"--openface=a:0\""),
            (&["--openface", "--pass-on", ":1"], "\":1\""),
            (&["--pass-on", "a:1"], "--pass-on goes with --openface"),
            (&["--turn-manager=1"], "\"--turn-manager=1\""),
            (&["--turn-manager=1,2,3"], "\"--turn-manager=1,2,3\""),
            (&["--turn-manager", "--language", "DE"], "\"DE\""),
            (
                &["--language", "FR"],
                "--language goes with --turn-manager or --counsellor",
            ),
            (&["--counsellor=x"], "\"--counsellor=x\""),
            (&["--counsellor", "--deepgram=x"], "\"--deepgram=x\""),
            (&["--deepgram"], "--deepgram goes with --counsellor"),
            (
                &["--counsellor", "--listen-automatically"],
                "--listen-automatically goes with --deepgram",
            ),
            (
                &["--counsellor", "--theme", "Tea"],
                "\"Tea\": one of Drinking, Smoking, Sport",
            ),
            (&["--theme", "Sport"], "--theme goes with --counsellor"),
            (
                &["--user-type", "Open"],
                "--user-type goes with --counsellor",
            ),
            (&["--condition", "RL"], "--condition goes with --counsellor"),
            (
                &["--system-prompt", "x"],
                "--system-prompt goes with --counsellor",
            ),
            (
                &["--shadow", "--counsellor"],
                "--counsellor does not go with --shadow",
            ),
            (
                &["--shadow", "--turn-manager"],
                "--turn-manager does not go with --shadow",
            ),
            (
                &["--shadow", "--modiff-vq"],
                "--modiff-vq does not go with --shadow",
            ),
            (
                &["--shadow", "--openface"],
                "--openface does not go with --shadow",
            ),
        ] {
            let error = read(args).unwrap_err();
            assert!(error.contains(why), "{args:?}: {error}");
        }
    }
}
