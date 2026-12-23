//! What a library for Java expects of Java: an "environment" with a table of functions
//! (<https://docs.oracle.com/javase/8/docs/technotes/guides/jni/spec/functions.html>). This one has those for strings
//! and exceptions. Any other ends the program, and says which it was: the library could not go on without an answer.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::ptr::null_mut;
use std::sync::LazyLock;

use jni_sys::{
    JNI_OK, JNIEnv, JNINativeInterface_, jboolean, jclass, jint, jobject, jsize, jstring,
    jthrowable,
};

/// An environment. A string of it, as a class, is a pointer to its text, which `strings` keeps.
#[repr(C)]
pub struct Java {
    /// First, since a library sees no more than this of an environment.
    functions: *const JNINativeInterface_,
    strings: RefCell<Vec<CString>>,
    thrown: RefCell<Option<String>>,
}

impl Java {
    /// In a box, for the library may keep the address.
    pub fn new() -> Box<Java> {
        Box::new(Java {
            functions: &raw const FUNCTIONS.0,
            strings: RefCell::default(),
            thrown: RefCell::default(),
        })
    }

    pub fn env(&self) -> *mut JNIEnv {
        (&raw const *self).cast_mut().cast()
    }

    /// A string for the library, until [`Java::done`].
    pub fn string(&self, text: &str) -> jstring {
        self.keep(modified_utf8(text))
    }

    fn keep(&self, text: CString) -> jobject {
        let at = text.as_ptr().cast_mut().cast();
        self.strings.borrow_mut().push(text);
        at
    }

    /// The text of a string that the library made, before [`Java::done`]; `None` for null.
    pub fn text(&self, string: jstring) -> Option<String> {
        // SAFETY: a string that is not null is one of `strings`.
        (!string.is_null()).then(|| unsafe { text_at(string.cast()) })
    }

    /// After a call: forgets its strings. The exception, if the library has thrown one.
    pub fn done(&self) -> Result<(), String> {
        self.strings.borrow_mut().clear();
        match self.thrown.take() {
            Some(exception) => Err(format!("CereProc: {exception}")),
            None => Ok(()),
        }
    }
}

unsafe fn text_at(text: *const c_char) -> String {
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

/// How JNI gives a text to a library: UTF-8, but with 0 in two bytes, and each half of a UTF-16 pair for itself, so
/// that a character beyond U+FFFF takes 6 bytes.
fn modified_utf8(text: &str) -> CString {
    let mut bytes = Vec::with_capacity(text.len() + 1);
    for unit in text.encode_utf16() {
        let low = |shift: u16| 0x80 | (unit >> shift & 0x3f) as u8;
        match unit {
            1..0x80 => bytes.push(unit as u8),
            0 | 0x80..0x800 => bytes.extend([0xc0 | (unit >> 6) as u8, low(0)]),
            _ => bytes.extend([0xe0 | (unit >> 12) as u8, low(6), low(0)]),
        }
    }
    CString::new(bytes).expect("no byte is 0")
}

struct Table(JNINativeInterface_);

// SAFETY: addresses of functions, never changed.
unsafe impl Send for Table {}
unsafe impl Sync for Table {}

static FUNCTIONS: LazyLock<Table> = LazyLock::new(|| Table(functions()));

unsafe extern "system" fn missing<const NUMBER: usize>() -> ! {
    eprintln!(
        "CereProc's library calls JNI function {NUMBER}, which greta-tts-cereproc-sys does not have. Their numbers: \
         https://docs.oracle.com/javase/8/docs/technotes/guides/jni/spec/functions.html"
    );
    std::process::abort()
}

macro_rules! missing {
    ($($tens:literal)*) => {
        [$(
            missing::<{ $tens * 10 }>, missing::<{ $tens * 10 + 1 }>, missing::<{ $tens * 10 + 2 }>,
            missing::<{ $tens * 10 + 3 }>, missing::<{ $tens * 10 + 4 }>, missing::<{ $tens * 10 + 5 }>,
            missing::<{ $tens * 10 + 6 }>, missing::<{ $tens * 10 + 7 }>, missing::<{ $tens * 10 + 8 }>,
            missing::<{ $tens * 10 + 9 }>,
        )*]
    };
}

fn functions() -> JNINativeInterface_ {
    const ALL: [unsafe extern "system" fn() -> !; 240] =
        missing!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23);
    const { assert!(size_of::<JNINativeInterface_>() <= size_of_val(&ALL)) };
    // SAFETY: the table is made of pointers only, no more than there are in ALL, and none of these comes back to a
    // caller that expects something of it.
    let mut functions: JNINativeInterface_ = unsafe { std::mem::transmute_copy(&ALL) };
    // SAFETY: every version of the table begins with those before it.
    let (old, newer) = unsafe {
        let all = &raw mut functions;
        (&mut (*all).v1_1, &raw mut (*all).v1_2)
    };
    old.FindClass = find_class;
    old.ThrowNew = throw_new;
    old.ExceptionOccurred = exception_occurred;
    old.ExceptionClear = exception_clear;
    old.DeleteLocalRef = delete_local_ref;
    old.NewStringUTF = new_string_utf;
    old.GetStringUTFLength = get_string_utf_length;
    old.GetStringUTFChars = get_string_utf_chars;
    old.ReleaseStringUTFChars = release_string_utf_chars;
    // SAFETY: as above.
    unsafe { (*newer).ExceptionCheck = exception_check };
    functions
}

/// # Safety
/// `env` is one that [`Java::env`] gave.
unsafe fn java<'a>(env: *mut JNIEnv) -> &'a Java {
    unsafe { &*env.cast::<Java>().cast_const() }
}

unsafe extern "system" fn find_class(env: *mut JNIEnv, name: *const c_char) -> jclass {
    unsafe { java(env).keep(CStr::from_ptr(name).into()) }
}

unsafe extern "system" fn throw_new(env: *mut JNIEnv, class: jclass, why: *const c_char) -> jint {
    let (class, why) = unsafe { (text_at(class.cast()), text_at(why)) };
    unsafe { java(env) }
        .thrown
        .replace(Some(format!("{class}: {why}")));
    JNI_OK
}

unsafe extern "system" fn exception_check(env: *mut JNIEnv) -> jboolean {
    unsafe { java(env) }.thrown.borrow().is_some()
}

unsafe extern "system" fn exception_occurred(env: *mut JNIEnv) -> jthrowable {
    match unsafe { exception_check(env) } {
        true => env.cast(),
        false => null_mut(),
    }
}

unsafe extern "system" fn exception_clear(env: *mut JNIEnv) {
    unsafe { java(env) }.thrown.take();
}

unsafe extern "system" fn delete_local_ref(_: *mut JNIEnv, _: jobject) {}

unsafe extern "system" fn new_string_utf(env: *mut JNIEnv, text: *const c_char) -> jstring {
    if text.is_null() {
        return null_mut();
    }
    unsafe { java(env).keep(CStr::from_ptr(text).into()) }
}

unsafe extern "system" fn get_string_utf_length(_: *mut JNIEnv, string: jstring) -> jsize {
    unsafe { CStr::from_ptr(string.cast()) }.count_bytes() as jsize
}

unsafe extern "system" fn get_string_utf_chars(
    _: *mut JNIEnv,
    string: jstring,
    copied: *mut jboolean,
) -> *const c_char {
    if !copied.is_null() {
        unsafe { *copied = false };
    }
    string.cast()
}

unsafe extern "system" fn release_string_utf_chars(_: *mut JNIEnv, _: jstring, _: *const c_char) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_go_out_as_jni_writes_them() {
        assert_eq!(modified_utf8("a é €").as_bytes(), "a é €".as_bytes());
        assert_eq!(modified_utf8("\0").as_bytes(), [0xc0, 0x80]);
        // The two halves of U+1F600, D83D and DE00.
        let emoji = [0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80];
        assert_eq!(modified_utf8("😀").as_bytes(), emoji);
    }

    /// All that a library made by SWIG may do with an exception.
    #[test]
    fn an_exception_is_kept_until_it_is_cleared_or_told() {
        let java = Java::new();
        let env = java.env();
        unsafe {
            let known = (**env).v1_2;
            assert!((known.ExceptionOccurred)(env).is_null());
            let class = (known.FindClass)(env, c"java/lang/Error".as_ptr());
            (known.ThrowNew)(env, class, c"one".as_ptr());
            assert!((known.ExceptionCheck)(env));
            let thrown = (known.ExceptionOccurred)(env);
            assert!(!thrown.is_null());
            (known.DeleteLocalRef)(env, thrown);
            (known.ExceptionClear)(env);
            assert!(!(known.ExceptionCheck)(env));
            (known.ThrowNew)(env, class, c"two".as_ptr());
        }
        assert_eq!(java.done(), Err("CereProc: java/lang/Error: two".into()));
        assert_eq!(java.done(), Ok(()));
    }

    #[test]
    fn a_string_goes_there_and_back() {
        let java = Java::new();
        let env = java.env();
        unsafe {
            let known = (**env).v1_1;
            let (string, mut copied) = (java.string("voilà"), true);
            assert_eq!((known.GetStringUTFLength)(env, string), 6);
            let chars = (known.GetStringUTFChars)(env, string, &raw mut copied);
            assert!(!copied);
            let made = (known.NewStringUTF)(env, chars);
            (known.ReleaseStringUTFChars)(env, string, chars);
            assert_eq!(java.text(made).as_deref(), Some("voilà"));
            assert!((known.NewStringUTF)(env, std::ptr::null()).is_null());
        }
        assert_eq!(java.text(null_mut()), None);
    }
}
