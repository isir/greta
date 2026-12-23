#!/bin/sh
# Records what Greta's own CereProcTTS makes of speeches, on the pretend engine
# (rust/crates/greta-tts-cereproc-sys/examples/pretend_engine.rs): one <voice>.tsv for each voice. Nothing of CereProc
# is used but its Java classes. JDK 8 in JAVA_HOME, the compiled jars (ant -f build-all.xml), and cargo; macOS or
# Linux. Never edit the recorded files by hand.
#
# record.sh <out.tsv> <folder of a voice> <library>: with another engine, such as the real one on Windows, in Git Bash
# (rust/README.md, "CereProc"). What a real voice says is not to be committed.
set -eu
# Java for Windows wants C:/..., and ; between the jars.
if command -v cygpath >/dev/null; then
    path() { cygpath -am "$1"; }
    sep=';'
else
    path() { (cd "$(dirname "$1")" && echo "$(pwd)/$(basename "$1")"); }
    sep=:
fi
here=$(path "$(dirname "$0")/record.sh")
here=${here%/*}
repo=$(path "$here/../../../../../../build-all.xml")
repo=${repo%/*}
java_home=${JAVA_HOME:?set JAVA_HOME to a JDK 8}
lib="$repo/bin/Common/Lib"
jars="$lib/Internal/*$sep$lib/External/*$sep$lib/External/cereproc/*"
case $(uname) in
Darwin) built=libpretend_engine.dylib library=macOS/libcerevoice_eng.dylib ;;
Linux) built=libpretend_engine.so library=Linux64/libcerevoice_eng.so ;;
*) built=pretend_engine.dll library=Win64/cerevoice_eng.dll ;;
esac
if [ $# -eq 0 ]; then
    (cd "$repo/rust" && cargo build --quiet -p greta-tts-cereproc-sys --example pretend_engine)
    engine="$repo/rust/target/debug/examples/$built"
else
    out=$(path "$1") folder=$(path "$2") engine=$(path "$3")
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/classes" "$tmp/libs/$(dirname $library)" "$tmp/voices/en-GB-Sarah"
cp "$engine" "$tmp/libs/$library"
cd "$tmp"
"$java_home/bin/javac" -encoding UTF-8 -cp "$jars" -d classes "$here/CereProcProbe.java"
cat >Greta.ini <<INI
DEFAULT_CHARACTER = ./character.ini
CURRENT_CHARACTER = PROBE
PROBE = ./character.ini
CEREPROC_DEPENDENCIES_PATH = /libs/
CEREPROC_VOICES_PATH = /voices/
INI

# probe <out> <language> <name> <calls.log> <fml>...
probe() {
    out=$1
    printf 'CEREPROC_LANG = %s\nCEREPROC_VOICE = %s\n' "$2" "$3" >character.ini
    calls=$4
    shift 4
    "$java_home/bin/java" -Djava.awt.headless=true -Dfile.encoding=UTF-8 -cp "classes$sep$jars" CereProcProbe \
        "$calls" "$out" "$@" >log.txt 2>&1 || {
        cat log.txt
        exit 1
    }
}

if [ $# -ne 0 ]; then
    cp -R "$folder" voices/
    voice=${folder##*/}
    touch calls.log
    probe "$out" "${voice%-*}" "${voice##*-}" calls.log "$here/sentences.xml" "$repo"/tests/fml/*.xml
    exit
fi

# record <out> <language> <name> <own: the voice is there; none: only the default one is> <fml>...
record() {
    out="$here/$1.tsv" language=$2 name=$3 speaks=$2-$3
    [ "$4" = own ] || speaks=en-GB-Sarah
    shift 4
    rm -rf voices
    mkdir -p voices/en-GB-Sarah "voices/$speaks"
    file=${speaks##*-}
    touch "voices/$speaks/cerevoice_${file}_48k_standard.voice" "voices/$speaks/$file.lic" "voices/$speaks/calls.log"
    probe "$out" "$language" "$name" "voices/$speaks/calls.log" "$@"
}
record fr-FR fr-FR Suzanne own "$here/sentences.xml" "$repo"/tests/fml/*.xml
record en-GB en-GB Sarah own "$here/sentences.xml"
record en-US en-US Hannah own "$here/sentences.xml"
record de-DE de-DE Gudrun own "$here/sentences.xml"
record es-ES es-ES Sara own "$here/sentences.xml"
record missing fr-FR Nobody none "$here/sentences.xml"
record unset "" "" none "$here/sentences.xml"
