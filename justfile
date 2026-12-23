# The checks that need no running Greta. `just` (https://just.systems, 1.42 or newer) is optional: every recipe is
# one plain command, and `just --list` shows them. A check that passes says so in one line, with the number of tests;
# one that fails shows all of its output.

quiet := 'q() { out=$("$@" 2>&1) || { code=$?; printf "%s\n" "$out" "FAILED: $*"; return $code; }; ' + \
    'n=$(printf "%s\n" "$out" | awk "{ for (i = 2; i <= NF; i++) if (\$i ~ /^passed/) n += \$(i - 1) } END { print n }"); ' + \
    'echo "ok: $*${n:+ ($n passed)}"; }; q'

# all four, as before every commit
[parallel]
check: fmt clippy test pytest

# formatting of the Rust code; `cargo fmt` in rust/ corrects it
fmt:
    @cd rust && {{ quiet }} cargo fmt --check

# lints of the Rust code
clippy:
    @cd rust && {{ quiet }} cargo clippy --quiet --all-targets -- -D warnings

# tests of the Rust code; with arguments only some: just test -p greta-bus
test *args:
    @cd rust && {{ quiet }} cargo test --quiet {{ args }}

# tests of the Python code that need no Greta; with arguments only some
pytest *args:
    @{{ quiet }} uv run pytest --quiet {{ args }}
