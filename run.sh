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
# Conda (needed by AzureTTS): added to the PATH if it is not already there,
#       from $CONDA_ROOT, otherwise ~/miniconda3 or ~/anaconda3.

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

# --- Conda (AzureTTS) ---
if ! command -v conda >/dev/null 2>&1; then
    found=
    for d in "$CONDA_ROOT" "$HOME/miniconda3" "$HOME/anaconda3"; do
        if [ -n "$d" ] && [ -x "$d/bin/conda" ]; then
            PATH="$d/condabin:$d/bin:$PATH"
            export PATH
            found=1
            break
        fi
    done
    [ -n "$found" ] || echo "Warning: conda not found (AzureTTS will not work). Set CONDA_ROOT."
fi

# --- Modular.jar compiled? ---
if [ ! -f "$BIN/Modular.jar" ]; then
    echo "bin/Modular.jar is missing: compile first with  ant -f build-all.xml"
    exit 1
fi

echo "Configuration: $CONFIG"
cd "$BIN" || exit 1
exec "$JAVA" -jar Modular.jar "$CONFIG"
