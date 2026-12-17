"""For each Greta source module: the supported configs that need it, and the modules that need it
to compile. A module can be archived when both lists are empty.

    uv run python tools/module_inventory.py              # every module
    uv run python tools/module_inventory.py OgrePlayer   # one module (folder name or path)

Reads bin/Modular.xml, the modules' nbproject/project.properties and tests/supported_configs.txt.
"""
from __future__ import annotations

import os
import re
import sys
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "bin"
SUPPORTED = ROOT / "tests" / "supported_configs.txt"
SOURCE_DIRS = ("core", "auxiliary", "tools")


def path_key(path: Path | str) -> str:
    return os.path.normcase(os.path.normpath(path))


# --- bin/Modular.xml ---

@dataclass
class Modular:
    libs: dict[str, Path]  # lib id -> jar
    lib_deps: dict[str, list[str]]  # lib id -> ids of its <depends>
    modules: dict[str, list[tuple[str, str]]]  # module name -> (class, lib id) of <object>, <frame>
    connectors: dict[str, list[tuple[str, str]]]  # connector id -> (class, lib id) of <input>, <output>

    def lib_closure(self, lib_ids) -> set[str]:
        """The libs and all their dependencies (unknown ids included, to be reported)."""
        seen: set[str] = set()
        stack = list(lib_ids)
        while stack:
            lib = stack.pop()
            if lib not in seen:
                seen.add(lib)
                stack.extend(self.lib_deps.get(lib, []))
        return seen

    def module_libs(self, name: str) -> set[str]:
        return self.lib_closure(lib for _, lib in self.modules.get(name, []))

    def connector_libs(self, name: str) -> set[str]:
        return self.lib_closure(lib for _, lib in self.connectors.get(name, []))


def read_modular(path: Path = BIN / "Modular.xml") -> Modular:
    root = ET.parse(path).getroot()

    def classes(parent, tags):
        return [(e.get("class"), e.get("lib_id")) for e in parent if e.tag in tags and e.get("lib_id")]

    libs, lib_deps = {}, {}
    for lib in root.find("libs").findall("lib"):
        libs[lib.get("id")] = BIN / lib.get("path")
        lib_deps[lib.get("id")] = [d.get("lib_id") for d in lib.findall("depends")]
    modules = {m.get("name"): classes(m, ("object", "frame")) for m in root.find("modules").findall("module")}
    connectors = {c.get("id"): classes(c, ("input", "output")) for c in root.find("connectors").findall("connector")}
    return Modular(libs, lib_deps, modules, connectors)


# --- configs ---

@dataclass
class Config:
    path: Path
    modules: set[str]
    connectors: set[str]

    @property
    def name(self) -> str:
        return self.path.relative_to(ROOT).as_posix()


def read_config(path: Path) -> Config:
    root = ET.parse(path).getroot()
    return Config(
        path,
        {e.get("module") for e in root.iter("element")},
        {c.get("connector") for c in root.iter("connection")},
    )


def supported_paths() -> list[Path]:
    lines = SUPPORTED.read_text(encoding="utf-8").splitlines()
    return [ROOT / line.strip() for line in lines if line.strip() and not line.startswith("#")]


def all_configs() -> list[Config]:
    configs = []
    for path in sorted((BIN / "Configurations").rglob("*.xml")):
        try:
            config = read_config(path)
        except ET.ParseError:
            continue
        if config.modules:
            configs.append(config)
    return configs


# --- source modules (NetBeans projects) ---

@dataclass
class Project:
    name: str  # e.g. auxiliary/TTS/AzureTTS
    jar: Path | None
    classpath: list[Path] = field(default_factory=list)
    needs: list[Project] = field(default_factory=list)  # to compile


def read_properties(path: Path) -> dict[str, str]:
    props, key, value = {}, None, ""
    for raw in path.read_text(encoding="latin-1").splitlines():
        line = raw.strip()
        if key is None:
            if not line or line.startswith(("#", "!")) or "=" not in line:
                continue
            key, value = (part.strip() for part in line.split("=", 1))
        else:
            value += line
        if value.endswith("\\"):
            value = value[:-1]
        else:
            props[key] = value
            key = None
    return props


def expand(value: str, props: dict[str, str]) -> str:
    for _ in range(10):
        expanded = re.sub(r"\$\{([^}]+)\}", lambda m: props.get(m.group(1), m.group(0)), value)
        if expanded == value:
            break
        value = expanded
    return value


def read_projects() -> list[Project]:
    projects = []
    for source in SOURCE_DIRS:
        for props_file in sorted((ROOT / source).glob("**/nbproject/project.properties")):
            directory = props_file.parent.parent
            props = read_properties(props_file)
            jar = Path(os.path.normpath(directory / expand(props["dist.jar"], props))) if "dist.jar" in props else None
            classpath = [
                Path(os.path.normpath(directory / entry))
                for entry in re.split(r"[:;]", expand(props.get("javac.classpath", ""), props))
                if entry.strip() and "${" not in entry
            ]
            projects.append(Project(directory.relative_to(ROOT).as_posix(), jar, classpath))
    by_jar = {path_key(p.jar): p for p in projects if p.jar}
    for project in projects:
        project.needs = [by_jar[path_key(e)] for e in project.classpath if path_key(e) in by_jar]
    return projects


# --- report ---

@dataclass
class Usage:
    project: Project
    libs: list[str]
    modules: list[str]
    supported: list[str]
    others: list[str]
    needed_by: list[str]

    @property
    def removable(self) -> bool:
        return not self.supported and not self.needed_by


def usage(project: Project, projects, modular: Modular, supported, configs) -> Usage:
    jar = path_key(project.jar) if project.jar else None
    libs = sorted(lib for lib, path in modular.libs.items() if path_key(path) == jar)
    modules = sorted(m for m in modular.modules if modular.module_libs(m) & set(libs))
    connectors = {c for c in modular.connectors if modular.connector_libs(c) & set(libs)}
    users = [c.name for c in configs if c.modules & set(modules) or c.connectors & connectors]
    supported_names = {c.name for c in supported}
    return Usage(
        project,
        libs,
        modules,
        [name for name in users if name in supported_names],
        [name for name in users if name not in supported_names],
        sorted(p.name for p in projects if project in p.needs),
    )


def find(projects: list[Project], name: str) -> Project:
    name = name.replace("\\", "/").strip("/")
    matches = [p for p in projects if p.name == name or p.name.endswith("/" + name)]
    if len(matches) != 1:
        known = ", ".join(p.name for p in projects)
        sys.exit(f"{name!r}: {len(matches)} matching modules. Known modules: {known}")
    return matches[0]


def print_detail(u: Usage) -> None:
    def show(title, items):
        print(f"{title} ({len(items)}):")
        for item in items:
            print(f"    {item}")

    print(u.project.name)
    print(f"jar: {u.project.jar.relative_to(ROOT).as_posix() if u.project.jar else '-'}")
    show("Modular.xml libs", u.libs)
    show("Modular.xml modules", u.modules)
    show("supported configs that need it", u.supported)
    show("other configs that load it (archived with it)", u.others)
    show("modules that need it to compile", u.needed_by)
    print("=> can be archived" if u.removable else "=> keep")


def main(argv: list[str]) -> None:
    modular = read_modular()
    projects = read_projects()
    configs = all_configs()
    supported = [read_config(path) for path in supported_paths()]
    if argv:
        for name in argv:
            print_detail(usage(find(projects, name), projects, modular, supported, configs))
            print()
        return
    rows = [usage(p, projects, modular, supported, configs) for p in projects]
    width = max(len(p.name) for p in projects)
    print(f"{'module':<{width}}  supported  others  needed by")
    for u in rows:
        needed_by = ", ".join(n.rsplit("/", 1)[-1] for n in u.needed_by) or "-"
        mark = "  (can be archived)" if u.removable else ""
        print(f"{u.project.name:<{width}}  {len(u.supported):>9}  {len(u.others):>6}  {needed_by}{mark}")


if __name__ == "__main__":
    main(sys.argv[1:])
