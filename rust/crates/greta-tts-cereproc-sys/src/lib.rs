//! CereProc's library, called as `CereProcTTS.java` calls it.
//!
//! CereProc is proprietary, and all there is of it is a library for Java, without a header or a C interface. So nothing
//! is linked: [`Engine::open`] loads the same file as Java and calls the same functions, with an environment of its own
//! in the place of Java's ([`java`]).

mod java;

use std::error::Error;
use std::path::Path;
use std::ptr::null_mut;

use java::Java;
use jni_sys::{JNIEnv, jclass, jfloat, jint, jlong, jobject, jshort, jstring};
use libloading::Library;

/// What an [`Item`] stands for (`CPRC_ABUF_TRANS_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Phone,
    Word,
    Mark,
    Error,
}

/// A part of what was said, from `start` to `end`, in seconds of the audio.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub start: f32,
    pub end: f32,
    pub name: String,
}

/// A text once said, in the order of the engine.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub items: Vec<Item>,
    /// One channel, at the rate of the voice.
    pub samples: Vec<i16>,
}

/// The library with an engine in it, and one voice once it is loaded. As in Java, nothing is ever given back.
pub struct Engine {
    call: Functions,
    java: Box<Java>,
    engine: jlong,
    voice: Option<Voice>,
}

struct Voice {
    channel: jint,
    rate: u32,
    language: String,
}

// SAFETY: the engine belongs to no thread (Java loads the voice on one and speaks on another), and `&mut` lets only one
// at a time speak.
unsafe impl Send for Engine {}

macro_rules! functions {
    ($($name:ident($($argument:ty),*) -> $result:ty;)*) => {
        /// The functions of `cerevoice_engJNI` that Greta uses.
        #[allow(non_snake_case)]
        struct Functions {
            $($name: unsafe extern "system" fn(*mut JNIEnv, jclass, $($argument),*) -> $result,)*
        }

        impl Functions {
            /// # Safety
            /// `library` is CereProc's, if it has functions of these names. The first that it does not have.
            unsafe fn of(library: &Library) -> Result<Functions, String> {
                Ok(Functions { $(
                    $name: {
                        let name = symbol(stringify!($name));
                        *unsafe { library.get(&name) }.map_err(|_| name)?
                    },
                )* })
            }
        }
    };
}

// Of `javap` on `cerevoice_eng.jar`.
functions! {
    CPRCEN_engine_new() -> jlong;
    CPRCEN_engine_load_voice(jlong, jstring, jstring, jint, jstring, jstring, jstring, jstring) -> jint;
    CPRCEN_engine_open_default_channel(jlong) -> jint;
    CPRCEN_channel_get_voice_info(jlong, jint, jstring) -> jstring;
    CPRCEN_engine_clear_callback(jlong, jint) -> jint;
    CPRCEN_engine_channel_speak(jlong, jint, jstring, jint, jint) -> jlong;
    CPRC_abuf_trans_sz(jlong) -> jint;
    CPRC_abuf_get_trans(jlong, jint) -> jlong;
    CPRC_abuf_trans_type(jlong, jobject) -> jint;
    CPRC_abuf_trans_start(jlong, jobject) -> jfloat;
    CPRC_abuf_trans_end(jlong, jobject) -> jfloat;
    CPRC_abuf_trans_name(jlong, jobject) -> jstring;
    CPRC_abuf_wav_sz(jlong) -> jint;
    CPRC_abuf_wav(jlong, jint) -> jshort;
}

/// JNI's name for a function of Java, in which `_` is written `_1`.
fn symbol(name: &str) -> String {
    let name = name.replace('_', "_1");
    format!("Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_{name}")
}

/// `CPRC_VOICE_LOAD`.
const LOAD: jint = 0;

impl Engine {
    /// Loads the library, which runs its code, and makes an engine in it.
    pub fn open(library: &Path) -> Result<Engine, String> {
        let name = library.display();
        // SAFETY: as safe as the file that the user has put there.
        let loaded = unsafe { Library::new(library) }.map_err(|why| {
            let system = why.source().map_or(String::new(), |why| format!(": {why}"));
            format!("cannot load {name}: {why}{system}")
        })?;
        // SAFETY: names that nobody else gives, and arguments as in the jar.
        let call = unsafe { Functions::of(&loaded) }
            .map_err(|it| format!("{name} is not CereProc's library for Java: no {it}"))?;
        std::mem::forget(loaded);
        let java = Java::new();
        // SAFETY: here and below, `call` holds the functions of the library, and gets what Java gives them.
        let engine = unsafe { (call.CPRCEN_engine_new)(java.env(), null_mut()) };
        java.done()?;
        if engine == 0 {
            return Err(format!("{name} makes no engine"));
        }
        Ok(Engine {
            call,
            java,
            engine,
            voice: None,
        })
    }

    /// Loads a voice, once; `false` if the engine does not want to, and it does not say why: a file that is not there
    /// or not one of its own, or a licence that is not for this voice or has ended.
    pub fn load(&mut self, voice: &Path, licence: &Path) -> Result<bool, String> {
        let file = |path: &Path| match path.to_str() {
            Some(path) => Ok(self.java.string(path)),
            None => Err(format!("{} is not Unicode", path.display())),
        };
        let (voice, licence) = (file(voice)?, file(licence)?);
        let none = || self.java.string("");
        let loaded = unsafe {
            (self.call.CPRCEN_engine_load_voice)(
                self.java.env(),
                null_mut(),
                self.engine,
                voice,
                none(),
                LOAD,
                licence,
                none(),
                none(),
                none(),
            )
        };
        self.java.done()?;
        if loaded == 0 {
            return Ok(false);
        }
        let open = self.call.CPRCEN_engine_open_default_channel;
        let channel = unsafe { open(self.java.env(), null_mut(), self.engine) };
        self.java.done()?;
        if channel == 0 {
            return Err("CereProc opens no channel for the voice".into());
        }
        let rate = self.info(channel, "SAMPLE_RATE")?;
        let language = self.info(channel, "LANGUAGE_CODE_ISO")?;
        let country = self.info(channel, "COUNTRY_CODE_ISO")?;
        self.voice = Some(Voice {
            channel,
            rate: match rate.trim().parse::<f32>() {
                Ok(rate) if rate >= 1.0 => rate as u32,
                _ => return Err(format!("CereProc's voice has the sample rate {rate:?}")),
            },
            language: format!("{language}-{country}"),
        });
        Ok(true)
    }

    fn info(&self, channel: jint, key: &str) -> Result<String, String> {
        let string = self.java.string(key);
        let ask = self.call.CPRCEN_channel_get_voice_info;
        let value = unsafe { ask(self.java.env(), null_mut(), self.engine, channel, string) };
        let value = self.java.text(value);
        self.java.done()?;
        value.ok_or_else(|| format!("CereProc does not tell the {key} of its voice"))
    }

    /// Samples per second of the voice, 0 without one.
    pub fn rate(&self) -> u32 {
        self.voice.as_ref().map_or(0, |voice| voice.rate)
    }

    /// The language of the voice, such as `fr-FR`; empty without one.
    pub fn language(&self) -> &str {
        self.voice.as_ref().map_or("", |voice| &voice.language)
    }

    /// Says `ssml`. Its length is told as in Java, that of its UTF-8. A character beyond U+FFFF is longer in what the
    /// engine gets, so it has to be written as its number (`&#x1f600;`), as Greta does, or the end is not said.
    pub fn speak(&mut self, ssml: &str) -> Result<Said, String> {
        let Some(voice) = &self.voice else {
            return Err("CereProc has no voice".into());
        };
        let (call, env, class) = (&self.call, self.java.env(), null_mut());
        unsafe { (call.CPRCEN_engine_clear_callback)(env, class, self.engine, voice.channel) };
        self.java.done()?;
        let (text, length) = (self.java.string(ssml), ssml.len() as jint);
        let speak = call.CPRCEN_engine_channel_speak;
        let said = unsafe { speak(env, class, self.engine, voice.channel, text, length, 1) };
        self.java.done()?;
        if said == 0 {
            return Err("CereProc gave no answer for this text".into());
        }

        let mut items = Vec::new();
        for index in 0..unsafe { (call.CPRC_abuf_trans_sz)(env, class, said) } {
            // Java's class for an item, which the functions take too, only keeps it from being collected.
            let object = null_mut();
            let (kind, start, end, name) = unsafe {
                let item = (call.CPRC_abuf_get_trans)(env, class, said, index);
                (
                    (call.CPRC_abuf_trans_type)(env, class, item, object),
                    (call.CPRC_abuf_trans_start)(env, class, item, object),
                    (call.CPRC_abuf_trans_end)(env, class, item, object),
                    (call.CPRC_abuf_trans_name)(env, class, item, object),
                )
            };
            let name = self.java.text(name).unwrap_or_default();
            self.java.done()?;
            items.push(Item {
                kind: match kind {
                    0 => Kind::Phone,
                    1 => Kind::Word,
                    2 => Kind::Mark,
                    3 => Kind::Error,
                    _ => return Err(format!("CereProc says something of the kind {kind}")),
                },
                start,
                end,
                name,
            });
        }
        let samples = 0..unsafe { (call.CPRC_abuf_wav_sz)(env, class, said) };
        let samples = samples
            .map(|index| unsafe { (call.CPRC_abuf_wav)(env, class, said, index) })
            .collect();
        self.java.done()?;
        Ok(Said { items, samples })
    }
}
