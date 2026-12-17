# Archived modules (`attic` branch)

Modules removed from the repository because no supported config uses them (`tests/supported_configs.txt`) and no kept module needs them to compile. Nothing is lost: the `attic` branch (= tag `v3-portable`) keeps the repository as it was before the cleanup.

Check a module before removing it: `uv run python tools/module_inventory.py <Module>`.

## Recovering a module

```
git checkout attic -- <paths listed below>
```

Then put back its entries (copy them from the same files in `attic`):
- `bin/Modular.xml`: its `<lib>`, `<module>` blocks, menu items and connectors;
- `application/Modular/nbproject/project.properties`: `project.<Module>`, `reference.<Module>.jar` and its line in `javac.classpath`;
- `application/Modular/nbproject/project.xml`: its `<reference>` block.

Recompile (`ant -f build-all.xml`) and add the configs that use it to `tests/supported_configs.txt`.

## Removed

| Module | Paths | Why |
|---|---|---|
| MultiLayerAttitudePlanner | `auxiliary/MultiLayerAttitudePlanner`, `bin/Common/Data/MultiLayerAttitude` | No config uses it |
| SequenceMining | `auxiliary/SequenceMining`, `bin/Common/Lib/External/sequencemining` | Only MultiLayerAttitudePlanner used it |
| ConversationalGaze | `auxiliary/ConversationalGaze` | No config uses it |
| SSI | `auxiliary/SSI`, `bin/Examples/SSI` | Only ConversationalGaze used it; no config uses it |
