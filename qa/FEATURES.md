# Prism feature checklist

These tables track user-facing behavior against Prism Launcher
[`2dc9d80eb`](https://github.com/PrismLauncher/PrismLauncher/tree/2dc9d80eb8054303bc6b96161897448997ab1511/launcher).
Prism is a source reference only. The desktop runner verifies Sheep.
Prism toolbar layouts, cat packs, legacy FTB and private codes are excluded.
Modrinth project links and direct HTTPS archive imports are covered separately.
CurseForge support is limited to local ZIP import and export. Catalog,
download, update and install-link workflows remain unavailable.
FTB App imports and the current FTB catalog are separate workflows.
The FTB Legacy catalog, installs and private codes are excluded.

Each row has a stable ID, a source reference on each side, an implementation assessment and the last recorded verification outcome.
The inventory includes platform-specific behavior, deliberate exclusions and Sheep additions.
The source review covers all 64 Qt forms at this revision, plus menus, shortcuts,
command-line actions and workflows defined in code. The validator checks for a
source mapping per form. Auditing individual actions, including dynamically
generated ones, still requires manual review when the pin changes.

| Area | Included behavior |
| --- | --- |
| [Launcher settings](features/launcher_settings.md) | General, language, appearance, Minecraft, tools, services and proxy |
| [Instance settings](features/instance_settings.md) | Per-instance overrides, launch options, commands and environment |
| [Instance management](features/instance_management.md) | Creation, icons, groups, copying, renaming, shortcuts and deletion |
| [Instance content](features/instance_content.md) | Resources, downloads, mods, packs, worlds, servers, screenshots, notes and logs |
| [Java](features/java.md) | Discovery, installations, runtime selection, memory, JVM arguments and testing |
| [Mod loaders](features/mod_loaders.md) | Minecraft version selection, loader families and component management |
| [Modpacks](features/modpacks.md) | Provider catalogs, install, import, export and updates |
| [Accounts](features/accounts.md) | Sign-in, selection, session reuse, skins and capes |
| [Launching](features/launching.md) | Launch actions, preparation, lifecycle and console |
| [Workspace](features/workspace.md) | Main window, setup, updates, CLI, links and Sheep tabs and panes |

## Reading a row

Prism paths start at `launcher/` in the pinned checkout. Sheep paths start at
`launcher/` here. The shorthand `gpui/` expands to `launcher/minecraft-workspace/src/`.
A dash means there is no corresponding source on that side. Multiple rows may exercise the
same underlying capability from different screens, so the totals count checklist entries.

| Implementation | Meaning |
| --- | --- |
| Present | A corresponding code path was identified. Runtime behavior is evaluated separately. |
| Partial | Sheep exposes part of the behavior. The mapping describes the gap. |
| Different | An alternate workflow, platform-specific adaptation or Sheep addition |
| Missing | No matching implementation was identified |
| Unavailable | Deliberately disabled or unavailable for the current target or provider |

`Not run` means there is no recorded result for the row. `Passed` means the linked
scenario's assertions succeeded on the recorded date. `Failed` means an assertion
disagreed with the expected behavior. `Blocked` means the runner could not complete
a check, for example because a control could not be identified. Treat results as
historical after code changes. Review the scenario before drawing conclusions about
nearby features. Opening a loader picker does not verify installation.

## Maintaining coverage

Run `python3 -B qa/checklist.py` from the repo root to validate source paths, IDs,
outcomes and scenario mappings and print totals. See the [runner guide](README.md)
for selecting scenarios and updating verification in place. Only a signed-in run
with `--record` writes results. Unselected rows retain their previous values.
Reset a changed behavior to `Not run` until it is verified again. To extend
coverage, add a row with a unique `area.action` ID and `Not run` as its
initial result. Register the associated scenario using the identical ID in
[`scenarios/__init__.py`](scenarios/__init__.py). Preserve IDs across changes to labels.
