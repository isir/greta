//! Greta's phonemes for the phones of CereProc (`CereProcConstants.java`).

use crate::speech::Sound;
use crate::speech::Sound::*;

/// What a phone becomes: one phoneme, or two that share its time. A phone that Java's table does not have is Greta's
/// phoneme of that name, else `e`. None for a language without a table.
pub fn sounds(language: &str, phone: &str) -> Vec<Sound> {
    let table = match language {
        "fr-FR" => french,
        "en-GB" => english,
        // `equalsIgnoreCase`
        _ if language.eq_ignore_ascii_case("en-US") => english,
        "de-DE" => german,
        _ => return Vec::new(),
    };
    match table(phone) {
        Some(sounds) => sounds.to_vec(),
        None => vec![Sound::named(phone).unwrap_or(e)],
    }
}

fn french(phone: &str) -> Option<&'static [Sound]> {
    Some(match phone {
        "sil" | "EE" => &[pause],
        "aa" | "an" | "in" => &[a],
        "a" => &[a1],
        "ai" => &[a, i],
        "e" | "e@" => &[E1],
        "au" | "oo" | "o" => &[o],
        "b" => &[b],
        "ch" | "sh" | "zh" | "jh" | "HH" => &[SS],
        "d" => &[d],
        "dh" => &[th],
        "@" | "ee" | "ex" | "@@" | "uh" => &[e],
        "ei" => &[e, i],
        "f" | "th" => &[f],
        "g" | "ng" | "KK" => &[g],
        "h" | "r" | "rr" | "R" | "RR" => &[r],
        "i" | "ii" => &[i],
        "i@" => &[i1],
        "k" => &[k],
        "l" => &[l],
        "m" => &[m],
        "n" | "ny" | "NN" => &[n],
        "oi" => &[o, i],
        "on" => &[O1],
        "ou" | "u" | "u@" | "yy" => &[u],
        "p" | "PP" => &[p],
        "s" => &[s],
        "t" | "TT" => &[t],
        "un" => &[e, n],
        "uu" => &[u1],
        "uy" => &[u, i],
        "v" => &[v],
        "w" => &[w],
        "y" => &[y],
        "z" | "Z" | "ZZ" => &[z],
        "wa" => &[o, a],
        "wi" => &[o, E1],
        "yn" | "yo" => &[i, o],
        "ye" => &[i, E1],
        "ya" => &[i, a],
        "yz" => &[i, z],
        _ => return None,
    })
}

fn english(phone: &str) -> Option<&'static [Sound]> {
    Some(match phone {
        "sil" => &[pause],
        "aa" => &[a],
        "a" => &[a1],
        "ai" => &[a, i],
        "e" | "e@" => &[E1],
        "au" => &[a, u],
        "b" => &[b],
        "ch" | "jh" => &[tS],
        "sh" | "zh" => &[SS],
        "d" => &[d],
        "dh" => &[th],
        "@" | "@@" | "uh" => &[e],
        "ei" => &[e, i],
        "f" | "th" => &[f],
        "g" | "ng" => &[g],
        "h" | "r" | "R" => &[r],
        "i" | "ii" => &[i],
        "i@" => &[i, e],
        "k" => &[k],
        "l" => &[l],
        "m" => &[m],
        "n" => &[n],
        "oi" => &[o, i],
        "oo" | "o" => &[o],
        "ou" | "u" | "u@" => &[u],
        "p" => &[p],
        "s" => &[s],
        "t" => &[t],
        "uu" => &[u1],
        "v" => &[v],
        "w" => &[w],
        "y" => &[y],
        "z" => &[z],
        _ => return None,
    })
}

fn german(phone: &str) -> Option<&'static [Sound]> {
    Some(match phone {
        "sil" => &[pause],
        "a" => &[a1],
        "ah" => &[a],
        "ae" | "aeh" => &[E1],
        "e" | "eh" | "oe" | "oeh" => &[e],
        "i" | "ih" => &[i],
        "o" | "oh" => &[o],
        "oi" => &[o, i],
        "u" | "uh" => &[u],
        "ue" | "ueh" => &[u1],
        "p" => &[p],
        "b" => &[b],
        "t" => &[t],
        "d" => &[d],
        "g" => &[g],
        "k" => &[k],
        "f" => &[f],
        _ => return None,
    })
}
