#!/bin/sh
# Records special.ssml, emoji.ssml, accents.ssml and accents.tsv from the .xml files of these names with Greta's own
# classes: JDK 8 in JAVA_HOME and the compiled jars (ant -f build-all.xml). Never edit the recorded files by hand.
#
# The .ssml files are what AzureTTS sends to its worker for text that the test files do not have: special.xml has an
# ampersand, quotes, escaped brackets, `#!` and `!#`, a carriage return; accents.xml pitch accents of every type and
# level, also empty, overlapping or at no marker. accents.tsv is the intentions that FMLTranslator makes of accents.xml.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../../../.." && pwd)
java_home=${JAVA_HOME:?set JAVA_HOME to a JDK 8}
jars="$repo/bin/Common/Lib/Internal/*:$repo/bin/Common/Lib/External/*"
classes=$(mktemp -d)
trap 'rm -rf "$classes"' EXIT
"$java_home/bin/javac" -cp "$jars" -d "$classes" "$here/SsmlProbe.java" "$here/IntentionProbe.java"
cd "$repo/bin" # Greta.ini is read from the working directory
run() { "$java_home/bin/java" -Djava.awt.headless=true -cp "$classes:$jars" "$@"; }
run SsmlProbe "$here/special.xml" "$here/special.ssml"
run SsmlProbe "$here/emoji.xml" "$here/emoji.ssml"
run SsmlProbe "$here/accents.xml" "$here/accents.ssml"
run IntentionProbe "$here/accents.xml" "$here/accents.tsv"
