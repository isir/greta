"""Every supported config (tests/supported_configs.txt) can be loaded by Modular: each module and
connector it uses is declared in bin/Modular.xml, its libs and their dependencies exist, and each
class is in its jar (same check as Library.jarContainsClass).

Needs the compiled jars (ant -f build-all.xml), not a running Greta:
    uv run pytest tests/test_configs.py
"""
from __future__ import annotations

import sys
import zipfile
from functools import cache
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))

from module_inventory import ROOT, read_config, read_modular, supported_paths  # noqa: E402

MODULAR = read_modular()
CONFIGS = supported_paths()


@cache
def jar_entries(jar: Path) -> frozenset[str] | None:
    try:
        with zipfile.ZipFile(jar) as z:
            return frozenset(z.namelist())
    except (OSError, zipfile.BadZipFile):
        return None


def class_file(name: str) -> str:
    return name.replace(".", "/") + ".class"


def lib_problems(lib_ids) -> list[str]:
    problems = []
    for lib in sorted(MODULAR.lib_closure(lib_ids)):
        if lib not in MODULAR.libs:
            problems.append(f"lib {lib!r} not declared in Modular.xml")
        elif jar_entries(MODULAR.libs[lib]) is None:
            problems.append(f"lib {lib!r}: missing or unreadable {MODULAR.libs[lib].relative_to(ROOT).as_posix()}")
    return problems


def class_problems(classes, in_closure: bool) -> list[str]:
    """in_closure: the class may be in a dependency of the lib (connectors), not only in the lib."""
    problems = []
    for name, lib in classes:
        libs = MODULAR.lib_closure([lib]) if in_closure else {lib}
        jars = [jar_entries(MODULAR.libs[l]) for l in libs if l in MODULAR.libs]
        if not any(entries and class_file(name) in entries for entries in jars):
            problems.append(f"class {name} not in lib {lib!r}")
    return problems


def test_supported_list():
    assert CONFIGS, "tests/supported_configs.txt lists no config"
    missing = [p.relative_to(ROOT).as_posix() for p in CONFIGS if not p.is_file()]
    assert not missing, f"missing configs: {missing}"


@pytest.mark.parametrize("path", CONFIGS, ids=lambda p: p.stem)
def test_config(path: Path):
    config = read_config(path)
    problems = []
    for module in sorted(config.modules):
        if module not in MODULAR.modules:
            problems.append(f"module {module!r} not declared in Modular.xml")
            continue
        classes = MODULAR.modules[module]
        found = lib_problems(lib for _, lib in classes) + class_problems(classes, in_closure=False)
        problems += [f"module {module!r}: {p}" for p in found]
    for connector in sorted(config.connectors):
        if connector not in MODULAR.connectors:
            problems.append(f"connector {connector!r} not declared in Modular.xml")
            continue
        classes = MODULAR.connectors[connector]
        found = lib_problems(lib for _, lib in classes) + class_problems(classes, in_closure=True)
        problems += [f"connector {connector!r}: {p}" for p in found]
    assert not problems, f"{config.name}:\n  " + "\n  ".join(dict.fromkeys(problems))
