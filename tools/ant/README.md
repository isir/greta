# tools/ant

`org-netbeans-modules-java-j2seproject-copylibstask.jar`: NetBeans' Ant `CopyLibs` task, used by `build-all.xml` to compile Greta without NetBeans.

- **Source:** Apache NetBeans 25, `netbeans/java/ant/extra/`.
- **License:** Apache License 2.0.
- **Compatibility:** classes compiled for Java 8 (class version 52).

**Why it is needed:** modules that do not import `nbbuild.xml` (DeepASR, LLM, TurnManagement, etc.) go through the NetBeans CopyLibs step. That step writes `Class-Path: lib/...` into their manifest and copies their dependencies into `bin/Common/Lib/Internal/lib/`. Some modules compile only thanks to this transitive classpath (TurnManagement uses Signals without declaring it). Without this jar, the step fails silently and compilation breaks on a fresh clone.

`nblibraries.properties`: the library definitions that `application/Modular/nbproject/build-impl.xml` loads at startup. NetBeans had put them in `auxiliary/ircamAlign/lib/`; that module is archived (see `docs/attic.md`), so `build-all.xml` points Modular to this copy (`libraries.path`).
