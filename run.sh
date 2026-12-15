#!/bin/sh
# Launches Greta (Modular) with a configuration.
#
#   ./run.sh <alias>       configuration bin/Configurations/Minimal/<alias>.xml
#                          (e.g. ./run.sh minimal-visual, ./run.sh minimal-headless)
#   ./run.sh <file.xml>    any configuration, path relative to bin/ or absolute
#   ./run.sh               lists the aliases
#
# Java: $JAVA_HOME/bin/java if JAVA_HOME is set, otherwise java from the PATH.
#       Greta targets JDK 8.
# uv (needed by AzureTTS, which runs its Python worker with uv): must be on the PATH.

BIN="$(cd "$(dirname "$0")" && pwd)/bin"
MINIMAL="$BIN/Configurations/Minimal"

usage() {
    echo "Usage: ./run.sh <alias> | ./run.sh <config.xml>"
    echo
    echo "Available aliases:"
    for f in "$MINIMAL"/*.xml; do
        [ -e "$f" ] && echo "  $(basename "$f" .xml)"
    done
    exit 1
}

[ $# -ge 1 ] || usage

# --- resolve the configuration (alias, or path relative to bin/, or absolute) ---
if [ -f "$MINIMAL/$1.xml" ]; then
    CONFIG="$MINIMAL/$1.xml"
elif [ -f "$BIN/$1" ]; then
    CONFIG="$BIN/$1"
elif [ -f "$1" ]; then
    CONFIG="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
else
    echo "Unknown configuration: $1"
    echo
    usage
fi

# --- Java ---
if [ -n "$JAVA_HOME" ]; then
    JAVA="$JAVA_HOME/bin/java"
else
    JAVA=java
fi
if ! "$JAVA" -version 2>&1 | grep -q 'version "1\.8\.'; then
    echo "Warning: Greta targets JDK 8. Java in use:"
    "$JAVA" -version 2>&1 | grep -i version
    echo "Point JAVA_HOME to a JDK 8 (see BUILD.md)."
    echo
fi

# --- uv (AzureTTS) ---
if ! command -v uv >/dev/null 2>&1; then
    echo "Warning: uv not found on the PATH (AzureTTS will not work). See BUILD.md."
    echo
fi

# --- Modular.jar compiled? ---
if [ ! -f "$BIN/Modular.jar" ]; then
    echo "bin/Modular.jar is missing: compile first with  ant -f build-all.xml"
    exit 1
fi

echo "Configuration: $CONFIG"
cd "$BIN" || exit 1
exec "$JAVA" -Dfile.encoding=UTF-8 -jar Modular.jar "$CONFIG"
