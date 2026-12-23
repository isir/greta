//! A library with the interface of CereProc's Java library and nothing of CereProc in it: the tests of the Rust side
//! load it, and Java's own `CereProcTTS` too when its results are recorded (`greta-core/tests/fixtures/cereproc/`).
//! What it says is made up, always the same for the same text:
//!
//! - 50 ms of silence, then the words, then 80 ms; a word is a phone for each of its letters, `<break time="…ms"/>` is
//!   silence. Sample `i` is `i · 7919 mod 20011 − 10005`.
//! - A mark is where it stands in the text. One of the engine's own, `cptk_1`, comes first, as Java expects such.
//! - Without words there is no audio.
//!
//! Some words do more: `phones` has every phone of [`PHONES`] and [`OTHERS`], `unspeakable` is an error in the
//! transcription, `refused` makes the engine give nothing back, `exception` throws as SWIG does, `foreign` calls a
//! function of Java that the Rust side does not have.
//!
//! A voice is there if its file and its licence are, whatever they hold; its folder names it (`fr-FR-Suzanne`), and its
//! rate is in the name of the file (`…_48k_…`). If there is a file [`LOG`] beside it, the calls that count are written
//! there.

use std::ffi::{CStr, CString, c_char};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use jni_sys::{JNIEnv, jclass, jfloat, jint, jlong, jobject, jshort, jstring};

/// All that `CereProcConstants` has for any language.
const PHONES: &str = "@ @@ EE HH KK NN PP R RR TT Z ZZ a aa ae aeh ah ai an au b ch d dh e e@ ee eh ei ex f g h i i@ \
                      ih ii in jh k l m n ng ny o oe oeh oh oi on oo ou p r rr s sh sil t th u u@ ue ueh uh un uu uy v \
                      w wa wi y ya ye yn yo yy yz z zh";

/// Names of Greta's own phonemes, one of which has no lips, and some of nobody's.
const OTHERS: &str = "pause tS SS E1 O1 q X 9";

/// Beside the voice.
const LOG: &str = "calls.log";

struct Engine {
    voice: Option<Voice>,
    /// What was said last; it belongs to the engine, as with the real one.
    said: Said,
}

struct Voice {
    name: String,
    language: String,
    country: String,
    rate: i32,
    log: PathBuf,
}

#[derive(Default)]
struct Said {
    samples: i32,
    items: Vec<Item>,
}

struct Item {
    kind: jint,
    start: f32,
    end: f32,
    name: CString,
}

const PHONE: jint = 0;
const WORD: jint = 1;
const MARK: jint = 2;
const ERROR: jint = 3;

const CHANNEL: jint = 1;

fn log(file: &Path, line: &str) {
    if let Ok(mut to) = std::fs::OpenOptions::new().append(true).open(file) {
        writeln!(to, "{line}").unwrap();
    }
}

/// The text of a Java string: `None` for null.
unsafe fn text(env: *mut JNIEnv, string: jstring) -> Option<Vec<u8>> {
    if string.is_null() {
        return None;
    }
    unsafe {
        let chars = ((**env).v1_1.GetStringUTFChars)(env, string, null_mut());
        let bytes = CStr::from_ptr(chars).to_bytes().to_vec();
        ((**env).v1_1.ReleaseStringUTFChars)(env, string, chars);
        Some(bytes)
    }
}

unsafe fn string(env: *mut JNIEnv, chars: *const c_char) -> jstring {
    if chars.is_null() {
        return null_mut();
    }
    unsafe { ((**env).v1_1.NewStringUTF)(env, chars) }
}

/// The value of an attribute that a tag has, as it stands there.
fn attribute<'a>(tag: &'a str, name: &str) -> &'a str {
    let after = tag.split_once(&format!("{name}=\"")).unwrap().1;
    after.split_once('"').unwrap().0
}

struct Speaker {
    rate: i32,
    said: Said,
}

impl Speaker {
    fn now(&self) -> f32 {
        self.said.samples as f32 / self.rate as f32
    }

    fn item(&mut self, kind: jint, start: f32, name: &str) {
        let (end, name) = (self.now(), CString::new(name).unwrap());
        self.said.items.push(Item {
            kind,
            start,
            end,
            name,
        });
    }

    fn phone(&mut self, name: &str, ms: i32) {
        let start = self.now();
        self.said.samples += self.rate / 1000 * ms;
        self.item(PHONE, start, name);
    }

    fn word(&mut self, word: &str) {
        let start = self.now();
        let phones: Vec<&str> = PHONES.split_whitespace().collect();
        match word {
            "phones" => {
                let all = phones.into_iter().chain(OTHERS.split_whitespace());
                all.for_each(|phone| self.phone(phone, 3));
            }
            "unspeakable" => self.item(ERROR, start, "no such word"),
            _ => {
                for letter in word.chars().filter(|c| c.is_alphabetic()) {
                    let letter = letter as usize;
                    self.phone(
                        phones[letter * 31 % phones.len()],
                        41 + (letter * 17 % 70) as i32,
                    );
                }
            }
        }
        self.item(WORD, start, word);
    }
}

fn speak(rate: i32, text: &str) -> Said {
    let mut speaker = Speaker {
        rate,
        said: Said::default(),
    };
    let mut rest = text;
    let mut started = false;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let Some((tag, after)) = rest.split_once('>') else {
                break;
            };
            rest = after;
            if tag.starts_with("<mark ") {
                let now = speaker.now();
                speaker.item(MARK, now, attribute(tag, "name"));
            } else if tag.starts_with("<break ") {
                let ms = attribute(tag, "time").trim_end_matches("ms");
                speaker.phone("sil", ms.parse().unwrap());
            }
            continue;
        }
        let (words, after) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
        rest = after;
        for word in words.split_whitespace() {
            if !started {
                started = true;
                speaker.item(MARK, 0.0, "cptk_1");
                speaker.phone("sil", 50);
            }
            speaker.word(word);
        }
    }
    if started {
        speaker.phone("sil", 80);
    }
    speaker.said
}

macro_rules! native {
    ($name:ident($env:ident $(, $arg:ident: $of:ty)*) $(-> $back:ty)? $body:block) => {
        /// # Safety
        /// Called by Java, or by who does as Java does.
        #[unsafe(no_mangle)]
        #[allow(non_snake_case)]
        pub unsafe extern "system" fn $name($env: *mut JNIEnv, _: jclass $(, $arg: $of)*) $(-> $back)? {
            let _ = &$env;
            #[allow(unused_unsafe)]
            unsafe { $body }
        }
    };
}

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1new(env) -> jlong {
    let engine = Engine { voice: None, said: Said::default() };
    Box::into_raw(Box::new(engine)) as jlong
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1load_1voice(
    env, engine: jlong, voice: jstring, config: jstring, how: jint, licence: jstring, root: jstring,
    certificate: jstring, key: jstring
) -> jint {
    let texts = [voice, config, licence, root, certificate, key];
    let texts = texts.map(|string| text(env, string).map(|t| String::from_utf8(t).unwrap()));
    let [Some(voice), Some(config), Some(licence), Some(root), Some(certificate), Some(key)] = texts else {
        return 0;
    };
    let voice = Path::new(&voice);
    let there = voice.is_file() && Path::new(&licence).is_file();
    let file = voice.file_name().unwrap().to_string_lossy();
    let as_java = how == 0 && [config, root, certificate, key].iter().all(String::is_empty);
    let log_file = voice.with_file_name(LOG);
    log(&log_file, &format!("load {file} there={there} as_java={as_java}"));
    if !there {
        return 0;
    }
    let folder = voice.parent().unwrap().file_name().unwrap().to_string_lossy();
    let mut parts = folder.splitn(3, '-').map(String::from);
    let mut part = || parts.next().unwrap();
    let (language, country, name) = (part(), part(), part());
    let rate = file.split('_').find_map(|part| part.strip_suffix('k')).unwrap();
    let rate = rate.parse::<i32>().unwrap() * 1000;
    (*(engine as *mut Engine)).voice = Some(Voice { name, language, country, rate, log: log_file });
    1
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1unload_1voice(
    env, engine: jlong, index: jint
) -> jint {
    (index == 0 && (*(engine as *mut Engine)).voice.take().is_some()).into()
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1open_1default_1channel(
    env, engine: jlong
) -> jint {
    if (*(engine as *mut Engine)).voice.is_some() { CHANNEL } else { 0 }
});

unsafe fn info(env: *mut JNIEnv, engine: jlong, key: jstring) -> jstring {
    unsafe {
        let Some(voice) = &(*(engine as *const Engine)).voice else {
            return null_mut();
        };
        let value = match &text(env, key).unwrap()[..] {
            b"SAMPLE_RATE" => voice.rate.to_string(),
            b"LANGUAGE_CODE_ISO" => voice.language.clone(),
            b"COUNTRY_CODE_ISO" => voice.country.clone(),
            b"VOICE_NAME" => voice.name.clone(),
            _ => return null_mut(),
        };
        string(env, CString::new(value).unwrap().as_ptr())
    }
}

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1channel_1get_1voice_1info(
    env, engine: jlong, channel: jint, key: jstring
) -> jstring {
    if channel == CHANNEL { info(env, engine, key) } else { null_mut() }
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1get_1voice_1info(
    env, engine: jlong, index: jint, key: jstring
) -> jstring {
    if index == 0 { info(env, engine, key) } else { null_mut() }
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1clear_1callback(
    env, engine: jlong, channel: jint
) -> jint {
    let _ = engine;
    (channel == CHANNEL).into()
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRCEN_1engine_1channel_1speak(
    env, engine: jlong, channel: jint, ssml: jstring, length: jint, flush: jint
) -> jlong {
    let engine = &mut *(engine as *mut Engine);
    let (Some(voice), Some(ssml), CHANNEL, 1) = (&engine.voice, text(env, ssml), channel, flush) else {
        return 0;
    };
    // As long as it is told, which is not always all of it.
    let ssml = &ssml[..ssml.len().min(length as usize)];
    let ssml = String::from_utf8_lossy(ssml);
    if ssml.contains("refused") {
        return 0;
    }
    if ssml.contains("exception") {
        let class = ((**env).v1_1.FindClass)(env, c"java/lang/NullPointerException".as_ptr());
        ((**env).v1_1.ThrowNew)(env, class, c"it did not want to".as_ptr());
        return 0;
    }
    if ssml.contains("foreign") {
        ((**env).v1_1.GetSuperclass)(env, null_mut());
    }
    engine.said = speak(voice.rate, &ssml);
    log(&voice.log, &format!("speak {}", ssml.replace('\n', "\\n")));
    &raw const engine.said as jlong
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1trans_1sz(env, said: jlong) -> jint {
    let said = said as *const Said;
    said.as_ref().map_or(0, |said| said.items.len() as jint)
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1get_1trans(
    env, said: jlong, index: jint
) -> jlong {
    let items = &(*(said as *const Said)).items;
    items.get(index as usize).map_or(null(), |item| item as *const Item) as jlong
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1trans_1type(
    env, item: jlong, _proxy: jobject
) -> jint { (*(item as *const Item)).kind });

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1trans_1start(
    env, item: jlong, _proxy: jobject
) -> jfloat { (*(item as *const Item)).start });

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1trans_1end(
    env, item: jlong, _proxy: jobject
) -> jfloat { (*(item as *const Item)).end });

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1trans_1name(
    env, item: jlong, _proxy: jobject
) -> jstring { string(env, (*(item as *const Item)).name.as_ptr()) });

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1wav_1sz(env, said: jlong) -> jint {
    let said = said as *const Said;
    said.as_ref().map_or(0, |said| said.samples)
});

native!(Java_com_cereproc_cerevoice_1eng_cerevoice_1engJNI_CPRC_1abuf_1wav(
    env, said: jlong, index: jint
) -> jshort {
    let _ = said;
    (i64::from(index) * 7919 % 20011 - 10005) as jshort
});
