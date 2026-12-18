# Mod loaders and version components

| ID | Behavior | Prism | Sheep | Implementation | Verification |
| --- | --- | --- | --- | --- | --- |
| mod_loaders.picker | Show Fabric, Forge and Quilt in the new instance loader picker | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/view/add/custom.rs` | Present | Not run |
| mod_loaders.open_version_page | Open Version with the current on-disk component profile and surface malformed data | `ui/pages/instance/VersionPage.cpp`, `minecraft/PackProfile.cpp` | `gpui/workspace/editor.rs`, `gpui/workspace/editor/navigation.rs`, `gpui/workspace/editor/versions.rs`, `sheep/InstanceVersions.cpp`, `minecraft/PackProfile.cpp` Sheep reads the local profile on open. Explicit Reload resolves online. | Different | Not run |
| mod_loaders.list_components | List installed component names, IDs, versions and state | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.filter_components | Search installed components | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs` Also matches displayed UID and status. | Present | Not run |
| mod_loaders.component_warnings | Inspect warnings and errors for the selected component | `ui/pages/instance/VersionPage.cpp`, `ui/widgets/InfoFrame.ui`, `minecraft/Component.cpp` | `gpui/workspace/editor/versions.rs` `sheep/InstanceVersions.cpp` Reports local component errors and warnings. | Present | Not run |
| mod_loaders.choose_minecraft | Choose a Minecraft version for a new instance | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/creation.rs` | Present | Not run |
| mod_loaders.filter_minecraft | Filter releases, snapshots, alpha, beta and experimental Minecraft builds | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/view/add/custom.rs`, `gpui/workspace/creation.rs` · Sheep initially shows releases and offers a separate Old Snapshots filter and text search. | Present | Not run |
| mod_loaders.refresh_minecraft_catalog | Refresh the Minecraft versions catalog on demand during creation | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace.rs`, `gpui/workspace/creation.rs`, `gpui/workspace/view.rs`, `gpui/workspace/palette/create.rs` | Present | Not run |
| mod_loaders.minecraft_version_details | Read Minecraft version dates, release types and recommendations | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/version_list.rs` | Present | Not run |
| mod_loaders.create_vanilla | Create an instance with no mod loader | `ui/pages/modplatform/CustomPage.cpp` | `sheep/Library.cpp` | Present | Not run |
| mod_loaders.choose_creation_loader | Select a loader family during instance creation | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/view/add/custom.rs`, `gpui/workspace/creation.rs` · An incompatible loader blocks submission until a compatible choice or None is selected. | Present | Not run |
| mod_loaders.choose_creation_loader_version | Select a compatible mod loader version during instance creation | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/creation.rs` | Present | Not run |
| mod_loaders.refresh_creation_loader_catalog | Refresh loader versions during instance creation | `ui/pages/modplatform/CustomPage.cpp` | `gpui/workspace/creation.rs` | Present | Not run |
| mod_loaders.open_loader_picker | Open Install Loader for an existing instance | `ui/dialogs/InstallLoaderDialog.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.choose_loader_version | Choose a compatible version in the loader picker | `ui/dialogs/InstallLoaderDialog.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.refresh_loader_catalog | Refresh the loader picker version list | `ui/dialogs/InstallLoaderDialog.cpp` | `gpui/workspace/editor/versions.rs` The Install Loader page loads its catalog when opened and can refresh it on demand. | Present | Not run |
| mod_loaders.install_forge | Install Forge on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_neoforge | Install NeoForge on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_fabric | Install Fabric on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_quilt | Install Quilt on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_liteloader | Install LiteLoader on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_babric | Install Babric on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_bta_babric | Install BTA Babric on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_legacy_fabric | Install Legacy Fabric on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_ornithe | Install Ornithe on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.install_rift | Install Rift on a compatible Minecraft version | `minecraft/ModLoaderType.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.conflicting_loaders | Choose whether to keep, disable or uninstall a conflicting installed loader | `ui/dialogs/InstallLoaderDialog.cpp` | `sheep/InstanceVersions.cpp`, `minecraft/PackProfile.cpp`, `gpui/workspace/editor/versions.rs` Sheep groups stock choices before applying and rejects custom conflicts. | Different | Not run |
| mod_loaders.change_minecraft | Change an existing instance’s Minecraft version | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs`, `gpui/workspace/editor/navigation.rs` Sheep uses a catalog page with history navigation and a row action. | Present | Not run |
| mod_loaders.change_loader_version | Change an installed loader’s version | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.recommend_lwjgl | Recommend the LWJGL version required by the selected Minecraft version | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/InstanceVersions.cpp` The LWJGL 3 catalog uses history navigation and a row action. | Present | Not run |
| mod_loaders.change_mappings_version | Change an installed intermediary mappings version | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.change_component_version | Choose a different version for an installed catalog component | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.enable_component | Enable a disabled component | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/InstanceVersions.cpp` The Status column reports the persisted state without changing selection. | Present | Not run |
| mod_loaders.disable_component | Disable a component | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/InstanceVersions.cpp` The Status column reports the persisted state without changing selection. | Present | Not run |
| mod_loaders.remove_component | Remove an installed component | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.move_component_up | Move a component earlier in the application order | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.move_component_down | Move a component later in the application order | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.customize_component | Create a local override of a stock component | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.edit_component | Open a component override for editing | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs` | Present | Not run |
| mod_loaders.revert_component | Revert a component to its default metadata | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.import_component | Import local component JSON | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.add_empty_component | Create an empty custom component | `ui/pages/instance/VersionPage.cpp`, `ui/dialogs/NewComponentDialog.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/InstanceVersions.cpp` The dialog keeps Version visible and supports an optional ID. | Present | Not run |
| mod_loaders.add_jar_mod | Add a local JAR mod to Minecraft.jar | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.replace_minecraft_jar | Replace the Minecraft JAR | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.add_java_agent | Add a local Java agent JAR | `ui/pages/instance/VersionPage.cpp` | `sheep/InstanceVersions.cpp` | Present | Not run |
| mod_loaders.reload_components | Reload all component metadata | `ui/pages/instance/VersionPage.cpp`, `minecraft/PackProfile.cpp`, `minecraft/ComponentUpdateTask.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/InstanceVersions.cpp`, `sheep/Library.cpp` | Present | Not run |
| mod_loaders.download_all | Download all files needed for launch from Version | `ui/pages/instance/VersionPage.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/Library.cpp` | Present | Not run |
| mod_loaders.open_minecraft_folder | Open the Minecraft folder from Version | `ui/pages/instance/VersionPage.cpp`, `DesktopServices.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/Library.cpp` | Present | Not run |
| mod_loaders.open_libraries_folder | Open the local libraries folder from Version | `ui/pages/instance/VersionPage.cpp`, `DesktopServices.cpp` | `gpui/workspace/editor/versions.rs`, `sheep/Library.cpp` | Present | Not run |
