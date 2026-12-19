# SPDX-License-Identifier: GPL-3.0-only
"""Scenario registry. Every normal selection requires the signed-in preflight."""
from contextlib import nullcontext
from dataclasses import dataclass
from functools import partial
from typing import Callable

from . import accounts, instance_settings, java, launcher_settings, launching, mod_loaders, modpacks, workspace
from .instance_management import copy_options, groups, library, creation_flow
from .instance_management import delete_fallback, keyboard_navigation, creation_root, create_template, creation_icon, custom_icon, copy, group_icon, rename, restore_selection, shortcut, undo_trash
from .launching import console_upload, console_lifecycle, runtime_arguments, legacy_live, real_game
from . import settings_scroll
from .launcher_settings import profilers, playtime, sorting, appearance_packs, theme_controls, mods_toggles, mod_behavior, network_settings, console_settings, runtime_parity, service_settings, notifications
from .launching import profiler
from .modpacks import archive_clients, archives, atl_options, external_packs, ftb_app_import, import_page, live_archives, platform_archives, real_archive_import
from .accounts import avatar, offline, skins
from .accounts import instance_profile, launch_account, order
from .launching import download_failures
from .instance_content import open_resource_target, resource_updates, resource_optional_dependencies, resource_dependencies, resource_bulk_queue, resource_install_loader_prompt, resource_project_details, resource_filters, resource_search_sort, download_world_data_packs, download_texture_packs, change_version_texture_packs, mod_verify_dependencies, mod_metadata_export, resource_homepage, resource_columns, sort_installed, resource_details, resource_drag_drop, archived_log_upload, screenshot_upload, server_refresh, notes_long, archived_log_refresh, reset_metadata_resource_types, world_refresh, resource_count, reset_metadata_resource_packs
from .instance_settings import help as instance_help
from .instance_settings import hide_launcher, quick_play, window_maximized, window_layout_guards, window_concurrent, window_size, command_variables, open_global, environment_clear
from .launching import progress
from .mod_loaders import version_controls
from .mod_loaders import download_all, conflicting_loaders, refresh_minecraft_catalog, version_folders, component_warnings, reload_components, recommend_lwjgl, version_open
from .java import catalog_sources, global_installation, pins, download_abort, instance_download, catalog_filter_refresh, instance_detect, instance_memory_notice
from .launching import account as launch_identity
from .launching import prelaunch_profile, restart, stop
from .workspace import bundled_tabs, application_icon, caret_blink, library_actions, clear_metadata, single_instance


@dataclass(frozen=True)
class Scenario:
    id: str
    description: str
    action: Callable
    manages_app: bool = False
    game: bool = False


SESSION = Scenario("accounts.saved_session", "Verify the saved default and Signed In state", accounts.exercise)
CHOOSER = (
    Scenario("accounts.clear_default", "Sheep only: ask each time, cancel, verify pin bypass and restore",
             partial(launch_account.exercise, games=False), manages_app=True),
    Scenario("accounts.choose_once", "Sheep only: choose once and retain Ask",
             partial(launch_account.exercise, games=True, remember=False), manages_app=True, game=True),
    Scenario("accounts.pick_at_launch", "Sheep only: remember the original profile and restart",
             partial(launch_account.exercise, games=True), manages_app=True, game=True),
)
MOVES = tuple(
    Scenario("accounts.move_account_" + direction, f"Drag a saved account {direction}, restart and restore the original order",
             partial(order.exercise, direction=direction), manages_app=True)
    for direction in ("up", "down")
)


def live_skin_round_trip(ui, app):
    from .accounts import live_skin
    ui.skin_reset_result = live_skin.exercise(ui, app)


def require_skin_reset(ui, app):
    # Apply, reset and restoration share one operation to minimize public profile changes.
    if not hasattr(ui, "skin_reset_result"):
        raise RuntimeError("Skin reset and restoration were not verified in the paired scenario")
    result = ui.skin_reset_result
    del ui.skin_reset_result
    if result is not None:
        raise result


ACCOUNT_OPT_IN = (
    Scenario("accounts.refresh", "Refresh the signed-in default and verify the persisted account store",
             skins.refresh, manages_app=True),
    Scenario("accounts.skin_apply", "Apply a test skin, reset and restore the original appearance",
             live_skin_round_trip, manages_app=True),
    Scenario("accounts.skin_reset", "Require a verified reset and restoration in the same run",
             require_skin_reset, manages_app=True),
    Scenario("accounts.offline_profile", "Create, restart, reject duplicates and remove a temporary offline profile",
             offline.profile, manages_app=True),
    Scenario("accounts.skin_import_url", "Import a public sample texture by HTTPS and verify its checksum after restart",
             partial(skins.remote_import, player=False), manages_app=True),
    Scenario("accounts.skin_import_player", "Resolve the public sample player and verify its texture after restart",
             partial(skins.remote_import, player=True), manages_app=True),
)
RENAME = Scenario("instance_management.rename", "Rename and verify the original folder after restart", rename.exercise)
REAL_ARCHIVES = Scenario("modpacks.real_archive_import", "Import public archives and compare their contents after restart",
                         real_archive_import.exercise, manages_app=True)
ARCHIVE_CLIENTS = tuple(archive_clients.cases(Scenario))
CASES = (
    SESSION,
    Scenario("workspace.quit", "Quit with Launcher Settings open, relaunch, and repeat after closing and reopening Settings",
             workspace.quit_with_settings, manages_app=True),
    Scenario("workspace.caret_blink", "Check shared caret blinking, editing resets and focus transitions", caret_blink.exercise, manages_app=True),
    Scenario("workspace.activate_existing", "Check startup forwarding, activation, concurrent senders and the primary PID",
             single_instance.activate, manages_app=True),
    Scenario("workspace.forward_import", "Check forwarded archives, local resources and exact Modrinth projects, and verify a pack after restart",
             single_instance.forward_import, manages_app=True),
    Scenario("workspace.forward_launch_validation", "Check missing instance, profile and world feedback without starting Minecraft",
             single_instance.forward_launch_validation, manages_app=True),
    Scenario("workspace.forward_launch", "Forward profile, offline world and loopback server launches to one running Sheep",
             single_instance.forward_launch, manages_app=True, game=True),
    *copy_options.cases(Scenario),
    *groups.cases(Scenario),
    *library.cases(Scenario),
    *creation_flow.scenarios(Scenario),
    Scenario("accounts.offline_validation", "Validate offline names and cancel without saving",
             offline.validation, manages_app=True),
    *(Scenario("accounts.skin_" + key, description, partial(skins.exercise, case=case), manages_app=True)
      for key, case, description in (
          ("import_file", "file", "Import a synthetic skin and verify persistence"),
          ("import_file_invalid", "file_invalid", "Reject invalid skin data"),
          ("import_url_invalid", "url_invalid", "Cancel and reject invalid skin URLs"),
          ("import_player_invalid", "player_invalid", "Cancel and reject invalid player names"),
          ("rename", "rename", "Rename a synthetic local skin and verify persistence"),
          ("delete", "delete", "Cancel then confirm synthetic skin deletion"),
          ("apply_cancel", "apply_cancel", "Cancel skin upload without changing the profile"),
          ("reset_cancel", "reset_cancel", "Cancel skin reset without changing the profile"),
      )),
    *ACCOUNT_OPT_IN,
    *CHOOSER,
    *MOVES,
    Scenario("accounts.instance_profile", "Pin a saved profile, reopen the instance and restore inheritance",
             partial(instance_profile.exercise, mode="settings"), manages_app=True),
    Scenario("accounts.instance_profile_missing", "Reject an unavailable pin and recover through launcher inheritance",
             partial(instance_profile.exercise, mode="missing"), manages_app=True),
    Scenario("accounts.instance_profile_launch", "Verify the actual player after restarting with a saved instance profile",
             partial(instance_profile.exercise, mode="launch"), manages_app=True, game=True),
    Scenario("accounts.instance_profile_precedence", "A primary shortcut overrides a secondary instance pin",
             partial(instance_profile.exercise, mode="precedence"), manages_app=True, game=True),
    *(Scenario(f"launching.legacy_live_{mode}", "Probe the shipped legacy handler against the live " + mode + " service",
               partial(legacy_live.exercise, mode=mode), manages_app=True, game=True)
      for mode in ("skin", "cape", "join")),
    Scenario("launching.console_in_game_crash", "Verify console policy after Minecraft’s in-game debug crash",
             real_game.in_game_crash, manages_app=True, game=True),
    Scenario("launching.console_show_on_launch", "Verify automatic Logs visibility during a held launch",
             console_lifecycle.show_on_launch, manages_app=True, game=True),
    Scenario("launching.console_show_on_error", "Verify automatic Logs visibility after a synthetic failed launch",
             console_lifecycle.show_on_error, manages_app=True, game=True),
    Scenario("launching.console_auto_close", "Verify whether the Logs editor closes after normal Minecraft exit",
             console_lifecycle.auto_close, manages_app=True, game=True),
    Scenario("launching.download_failures", "Inspect and copy failed launch downloads, then cancel a delayed launch",
             download_failures.exercise, manages_app=True, game=True),
    Scenario("launching.stop_confirmation", "Cancel then confirm Force Stop against a single live client", stop.exercise, manages_app=True, game=True),
    Scenario("launcher_settings.nested_scroll", "Scroll the theme carousel, icon list and preview independently", settings_scroll.launcher, manages_app=True),
    Scenario("instance_settings.nested_scroll", "Scroll saved Quick Play destinations independently", settings_scroll.instance, manages_app=True),
    Scenario("launcher_settings.glass_controls", "Check Glass scope, inactive tab colors, slider visibility, bounds, live transparency and restart", theme_controls.glass_controls, manages_app=True),
    Scenario("launcher_settings.rex_presets", "Check Merino Dark Settings, Rex preset persistence, tab colors and pane headers", theme_controls.rex_presets, manages_app=True),
    Scenario("launcher_settings.compact_editor", "Edit, reset, save and reopen a four-color Sheep theme", theme_controls.compact_editor, manages_app=True),
    Scenario("launching.restart_running", "Cancel then confirm a restart and verify the replacement Java owner",
             stop.restart_running, manages_app=True, game=True),
    Scenario("launching.restart", "Restart from the launch pane, sidebar and editor, then cancel or report failure",
             restart.exercise, manages_app=True, game=True),
    Scenario("launching.prelaunch_profile_reload", "Preserve and resolve an external component profile after the pre-launch command",
             prelaunch_profile.exercise, manages_app=True, game=True),
    Scenario("launching.prelaunch_profile_invalid", "Reject and preserve a malformed profile written by the pre-launch command",
             partial(prelaunch_profile.exercise, case="malformed"), manages_app=True, game=True),
    Scenario("launching.prelaunch_profile_java", "Check the pinned Java again against the updated profile's Java requirement",
             partial(prelaunch_profile.exercise, case="java"), manages_app=True, game=True),
    Scenario("launcher_settings.theme_controls", "Render custom packs, cancel native dialogs and guard concurrent edits", theme_controls.exercise, manages_app=True),
    Scenario("launching.progress", "Observe aggregate download progress through signed-in client startup",
             progress.completion, manages_app=True, game=True),
    Scenario("launching.subtask_progress", "Observe determinate and indeterminate tasks and verify the completed library files",
             progress.completion, manages_app=True, game=True),
    Scenario("launching.cancel", "Cancel ongoing launch downloads and check for partial library files",
             partial(progress.exercise, mode="cancel"), manages_app=True, game=True),
    Scenario("launching.progress_failure", "Dismiss preparation progress after a failed download and verify the cache",
             partial(progress.exercise, mode="failure"), manages_app=True, game=True),
    Scenario("launching.offline_name", "Validate temporary names and cancel without creating a profile or launching",
             launch_identity.validation, manages_app=True, game=True),
    Scenario("launching.no_account_prompt", "Cancel and accept a synthetic sign-in offer, then cancel Microsoft login",
             partial(launch_identity.recovery, action="signIn"), manages_app=True, game=True),
    Scenario("launching.account_reauth", "Cancel and accept synthetic account reauthentication, then cancel Microsoft login",
             partial(launch_identity.recovery, action="reauthenticate"), manages_app=True, game=True),
    Scenario("launching.offline", "Verify a temporary name in a real non-demo game and no saved profile",
             launch_identity.offline, manages_app=True, game=True),
    Scenario("launching.launch_control", "Selected instance shows launch and edit controls", launching.launch_control, manages_app=True),
    Scenario("launching.profiler", "Hold VisualVM launch, verify helper arguments and continue a real client", partial(profiler.exercise, tool="jvisualvm"), manages_app=True, game=True),
    Scenario("launching.profiler_cancel", "Hold JProfiler launch and cancel while preserving the saved profiler", partial(profiler.exercise, tool="jprofiler"), manages_app=True, game=True),
    Scenario("launching.profiler_failure", "Report a missing or failing profiler helper and release the instance", profiler.failures, manages_app=True, game=True),
    Scenario("launcher_settings.theme_editor_window", "Open and cancel the Sheep Theme Editor", launcher_settings.theme_editor, manages_app=True),
    *(Scenario("instance_management.sort_" + key, "Check locale ordering, setting and restart for " + mode,
               partial(sorting.exercise, mode=mode), manages_app=True)
      for key, mode in (("name", "Name"), ("last_launch", "LastLaunch"), ("playtime", "Playtime"))),
    Scenario("launcher_settings.application_theme", "Select and reload Sheep colors and reject foreign definitions", partial(appearance_packs.exercise, icons=False), manages_app=True),
    Scenario("launcher_settings.icon_theme", "Apply Sheep icon themes on selection, verify restart and reject foreign packs", partial(appearance_packs.exercise, icons=True), manages_app=True),
    Scenario("launcher_settings.general", "Open sorting and rename preferences", launcher_settings.general),
    Scenario("launcher_settings.mods_and_modpacks_toggles", "Verify all seven Mods and Modpacks settings switches and preference persistence", mods_toggles.exercise, manages_app=True),
    *(Scenario(f"launcher_settings.{mode}", description, partial(network_settings.exercise, mode=mode),
               manages_app=True, game=mode != "concurrent_tasks")
      for mode, description in (
          ("concurrent_tasks", "Persist task concurrency and measure the peak of synthetic server checks"),
          ("concurrent_downloads", "Persist download concurrency and measure simultaneous loopback requests"),
          ("network_retry_limit", "Persist retry limits and count loopback failures and retries"),
          ("network_timeout", "Persist HTTP timeout and measure loopback disconnects"),
      )),
    Scenario("launcher_settings.minecraft_legacy_online_fixes", "Save and reload the global legacy online fixes switch",
             runtime_parity.legacy, manages_app=True),
    Scenario("launcher_settings.minecraft_use_system_glfw", "Toggle and reload all three global native library paths",
             runtime_parity.native, manages_app=True),
    Scenario("launcher_settings.environment_add", "Add, edit, remove and clear synthetic global environment variables",
             runtime_parity.environment, manages_app=True),
    Scenario("launcher_settings.minecraft_open_console", "Save and reload all three global console lifecycle switches",
             runtime_parity.console_switches, manages_app=True),
    Scenario("launcher_settings.notification_position", "Select, persist and apply a Settings popup position", notifications.position, manages_app=True),
    Scenario("launcher_settings.services_open", "Check Services API hints and the disabled CurseForge field", service_settings.services_open, manages_app=True),
    Scenario("launcher_settings.user_agent_default", "Show the built-in user agent and persist or clear a custom value", service_settings.user_agent_default, manages_app=True),
    Scenario("launcher_settings.paste_mclogs", "Use mclo.gs for retired paste providers and discard incompatible overrides", service_settings.provider, manages_app=True),
    Scenario("launcher_settings.paste_base_url", "Reject an invalid paste URL and persist a valid override", service_settings.base_url, manages_app=True),
    Scenario("launcher_settings.paste_base_default", "Restore the default paste URL and show it as a placeholder", service_settings.base_default, manages_app=True),
    *(Scenario(f"launcher_settings.{mode}", f"Restore the default {label.lower()} and show it as a placeholder",
               partial(service_settings.server_default, key=key, label=label, default=default), manages_app=True)
      for mode, key, label, default in (
          ("metadata_default", "MetaURLOverride", "Metadata server URL", "https://meta.prismlauncher.org/v1/"),
          ("assets_default", "ResourceURLOverride", "Assets server URL", "https://resources.download.minecraft.net/"),
          ("legacy_fml_default", "LegacyFMLLibsURLOverride", "Legacy FML libraries server URL", "https://files.prismlauncher.org/fmllibs/"),
      )),
    Scenario("launcher_settings.console_open", "Find the Console controls and preview on General", console_settings.console_open, manages_app=True),
    Scenario("launcher_settings.console_history_limit", "Validate, save and reopen the console history line limit",
             console_settings.history_limit, manages_app=True),
    Scenario("launcher_settings.console_overflow_stop", "Verify stop-on-overflow and rolling capture with synthetic live output",
             console_settings.overflow_stop, manages_app=True, game=True),
    Scenario("launcher_settings.console_font", "Set an installed console font and verify persistence after restart",
             console_settings.font_family, manages_app=True),
    Scenario("launcher_settings.console_font_size", "Validate, save and reopen the console font size",
             console_settings.font_size, manages_app=True),
    Scenario("launcher_settings.console_preview", "Verify console preview changes as font preferences change",
             console_settings.preview, manages_app=True),
    Scenario("launcher_settings.mod_download_baseline", "Install a mod and its required dependencies with provider metadata",
             mod_behavior.mod_downloads, manages_app=True),
    Scenario("launcher_settings.mod_metadata", "Check archive indexing with provider metadata enabled and disabled",
             partial(mod_behavior.mod_downloads, metadata=False), manages_app=True),
    Scenario("launcher_settings.mod_dependencies", "Install verified required dependencies and leave them manual with automatic dependency resolution disabled",
             partial(mod_behavior.mod_downloads, automatic_dependencies=False), manages_app=True),
    Scenario("launcher_settings.mod_incompatibilities", "Show warnings only when incompatible reporting and provider metadata are enabled",
             mod_behavior.incompatibilities, manages_app=True),
    Scenario("launcher_settings.modpack_update_prompt", "Keep explicit managed pack update confirmation with duplicate prompts disabled",
             partial(mod_behavior.update_prompt, skip=True), manages_app=True),
    *(Scenario(f"launcher_settings.duplicate_pack_prompt_{state}", "Check duplicate local packs with the skip prompt preference on and off",
               partial(mod_behavior.duplicate_pack_prompt, skip=state == "on"), manages_app=True) for state in ("off", "on")),
    Scenario("launcher_settings.duplicate_catalog_update", "Update a matching Modrinth project, then cancel a same-version duplicate",
             mod_behavior.duplicate_catalog_update, manages_app=True),
    Scenario("launcher_settings.download_on_creation", "Compare creation with and without the client download, without launching Minecraft",
             mod_behavior.creation_downloads, manages_app=True),
    *(Scenario(f"launcher_settings.{tool}_{mode}", f"{title} {description}",
               partial(profilers.exercise, tool=tool, mode=mode), manages_app=True)
      for tool, title in (("jprofiler", "JProfiler"), ("visualvm", "VisualVM"))
      for mode, description in (("path", "preserves typed paths after restart"),
                                ("check", "validates synthetic installs without rewriting the path"),
                                ("browse", "can cancel, reject or accept a native selection"))),
    Scenario("instance_management.total_playtime", "Count hidden instances, exclude opted-out time and hide zero", playtime.aggregate, manages_app=True),
    Scenario("launcher_settings.minecraft_show_total_playtime", "Toggle and persist visibility of total time", partial(playtime.aggregate, visibility=True), manages_app=True),
    Scenario("instance_management.playtime", "Check duration formatting in library, sidebar, overview and tooltip", playtime.formatting, manages_app=True),
    Scenario("launcher_settings.minecraft_playtime_hours", "Persist total hours and format after restart", partial(playtime.formatting, hours=True), manages_app=True),
    Scenario("accounts.account_avatar", "Verify account avatar rendering and read-only account controls", avatar.exercise, manages_app=True),
    Scenario("launcher_settings.minecraft_open", "Open global game window controls", launcher_settings.minecraft),
    Scenario("instance_content.mod_metadata_reset", "Reset metadata for mods", partial(reset_metadata_resource_types.exercise, kind="mods"), manages_app=True),
    Scenario("instance_content.reset_metadata_core_mods", "Reset metadata for core mods", partial(reset_metadata_resource_types.exercise, kind="core_mods"), manages_app=True),
    Scenario("instance_content.reset_metadata_nil_mods", "Reset metadata for nil mods", partial(reset_metadata_resource_types.exercise, kind="nil_mods"), manages_app=True),
    Scenario("instance_content.reset_metadata_shader_packs", "Reset metadata for shader packs", partial(reset_metadata_resource_types.exercise, kind="shader_packs"), manages_app=True),
    Scenario("instance_content.reset_metadata_texture_packs", "Reset metadata for texture packs", partial(reset_metadata_resource_types.exercise, kind="texture_packs"), manages_app=True),
    Scenario("instance_content.reset_metadata_data_packs", "Reset metadata for data packs", partial(reset_metadata_resource_types.exercise, kind="data_packs"), manages_app=True),
    Scenario("instance_content.reset_metadata_world_data_packs", "Reset metadata for world data packs", partial(reset_metadata_resource_types.exercise, kind="world_data_packs"), manages_app=True),
    Scenario("instance_content.reset_metadata_resource_packs", "Reset update metadata for selected resource packs", reset_metadata_resource_packs.exercise, manages_app=True),
    Scenario("instance_content.notes_view", "Read and copy long notes, and refuse excessively large notes", partial(notes_long.exercise, view=True), manages_app=True),
    Scenario("instance_content.notes_edit", "Save multiline Unicode notes and reject external changes", notes_long.exercise, manages_app=True),
    Scenario("launching.console_upload", "Confirm a live snapshot against a loopback paste service", console_upload.exercise, manages_app=True, game=True),
    Scenario("instance_content.archived_log_upload", "Confirm an anonymized synthetic log to a loopback-only paste fixture", archived_log_upload.exercise, manages_app=True),
    Scenario("instance_content.screenshot_upload", "Confirm synthetic images and a local album against a loopback-only fixture", screenshot_upload.exercise, manages_app=True),
    Scenario("instance_content.archived_log_refresh", "Reload plain and compressed archived logs and recover after a missing file", archived_log_refresh.exercise, manages_app=True),
    Scenario("instance_content.server_status", "Inspect loopback status, icon, players, and latency", partial(server_refresh.exercise, status_only=True), manages_app=True),
    Scenario("instance_content.server_refresh", "Refresh a changed loopback server list and status", server_refresh.exercise, manages_app=True),
    *(Scenario("instance_content." + case, "Verify native Add Local for " + kind, partial(resource_drag_drop.local_add, kind=kind), manages_app=True)
      for case, kind in (("local_add_resource_packs", "resource_packs"), ("local_add_mods", "mods"),
                         ("local_add_coremods", "core_mods"), ("local_add_nilmods", "nil_mods"),
                         ("local_add_shader_packs", "shader_packs"), ("local_add_texture_packs", "texture_packs"),
                         ("local_add_global_data_packs", "data_packs"), ("world_data_pack_add", "world_data_packs"))),
    Scenario("instance_content.open_resource_target", "Validate a compatible import target before copying an OS-opened resource", open_resource_target.exercise, manages_app=True),
    Scenario("workspace.open_file_event", "Receive resource documents through macOS LaunchServices", open_resource_target.exercise, manages_app=True),
    *(Scenario("instance_content.update_" + kind, "Review and apply an update to " + kind.replace("_", " "), partial(resource_updates.type_update, kind=kind), manages_app=True)
      for kind in resource_updates.TYPES),
    *(Scenario("instance_content." + key, "Choose update scope, channel and provider and review checked files", resource_updates.selection_and_review, manages_app=True)
      for key in ("resource_release_channels", "resource_updates_all", "choose_update_provider", "review_update_list")),
    Scenario("instance_content.continue_update_errors", "Cancel or continue after partial resource identification", resource_updates.failure_recovery, manages_app=True),
    Scenario("instance_content.resource_optional_dependencies", "Opt into optional dependencies in direct and queued installation", resource_optional_dependencies.exercise, manages_app=True),
    Scenario("instance_content.resource_dependencies", "Review dependency parents, preserve installed archives and reject stale plans", resource_dependencies.exercise, manages_app=True),
    Scenario("instance_content.resource_bulk_queue", "Review, cancel, recover and install multiple queued projects", resource_bulk_queue.exercise, manages_app=True),
    Scenario("instance_content.resource_install_loader_prompt", "Install a loader from a missing-loader prompt and resume mod browsing", resource_install_loader_prompt.exercise, manages_app=True),
    Scenario("instance_content.resource_project_details", "Verify Modrinth project bodies, links, navigation and browser handoff", resource_project_details.exercise, manages_app=True),
    Scenario("instance_content.resource_filters", "Apply, reset and validate online search facets", resource_filters.exercise, manages_app=True),
    Scenario("instance_content.resource_search_sort", "Compare all five Modrinth sort choices and reset pagination", resource_search_sort.exercise, manages_app=True),
    Scenario("instance_content.download_world_data_packs", "Download packs to exactly one synthetic world and reject replaced targets", download_world_data_packs.exercise, manages_app=True),
    Scenario("instance_content.download_texture_packs", "Install compatible Modrinth texture packs in the legacy directory", download_texture_packs.exercise, manages_app=True),
    Scenario("instance_content.change_version_texture_packs", "Change and back up a disabled legacy texture pack", change_version_texture_packs.exercise, manages_app=True),
    Scenario("instance_content.mod_verify_dependencies", "Verify installed selected or all mod dependencies without modifying archives", mod_verify_dependencies.exercise, manages_app=True),
    Scenario("instance_content.mod_metadata_export", "Export all or selected mod metadata to clipboard or file", mod_metadata_export.exercise, manages_app=True),
    Scenario("instance_content.resource_homepage", "Open validated unique synthetic installed homepages", resource_homepage.exercise, manages_app=True),
    Scenario("instance_content.resource_columns", "Persist resource columns and isolate overrides", resource_columns.exercise, manages_app=True),
    Scenario("instance_content.sort_installed", "Sort installed resources and preserve file identity on restart", sort_installed.exercise, manages_app=True),
    Scenario("instance_content.resource_details", "Inspect selected pack, mod and folder details and bounded aggregate metadata", resource_details.exercise, manages_app=True),
    Scenario("instance_content.resource_drag_drop", "Drag a tagged archive from Finder and verify a distinct installed copy", resource_drag_drop.exercise, manages_app=True),
    Scenario("instance_content.resource_count", "Verify installed, enabled, filtered and selected resource counts", resource_count.exercise, manages_app=True),
    Scenario("instance_content.world_refresh", "Refresh worlds and recover from missing or invalid saves", world_refresh.exercise, manages_app=True),
    Scenario("java.downloader_abort", "Cancel a managed Adoptium archive from global settings", partial(download_abort.exercise, instance=False), manages_app=True),
    Scenario("java.instance_download_abort", "Cancel a Mojang manifest download for the instance", partial(download_abort.exercise, instance=True), manages_app=True),
    Scenario("java.instance_downloader", "Open the instance Java catalog, check recommendations and cancel", partial(instance_download.exercise, cancel_only=True), manages_app=True),
    Scenario("java.instance_download_select", "Install a managed Java build and apply it only to the disposable instance", instance_download.exercise, manages_app=True),
    Scenario("java.downloader_recommended", "Compare recommended Adoptium Java majors with Mojang metadata", partial(catalog_sources.global_page, scenario=partial(catalog_filter_refresh.exercise, filter_only=True)), manages_app=True),
    Scenario("java.downloader_refresh", "Refresh the active Java provider and selected build metadata", partial(catalog_sources.global_page, scenario=catalog_filter_refresh.exercise), manages_app=True),
    Scenario("java.instance_detect", "Detect and cancel the scoped Java installation picker", partial(instance_detect.exercise, mode="detect"), manages_app=True, game=True),
    Scenario("java.instance_detect_select", "Select Java, check 32-bit advice and persist Java 17", instance_detect.exercise, manages_app=True, game=True),
    Scenario("java.global_detect", "Scan installed Java, check runtime details and 32-bit advice, refresh and cancel", partial(instance_detect.exercise, mode="global"), manages_app=True, game=True),
    Scenario("java.global_detect_select", "Choose detected Java and verify selection and reset over restarts", partial(instance_detect.exercise, mode="global_select"), manages_app=True, game=True),
    Scenario("java.global_browse", "Cancel, reject a non-executable file, and save a valid Java selection", global_installation.browse, manages_app=True, game=True),
    Scenario("java.global_test", "Test Java with fixed heap settings and JVM arguments, then report an empty path", global_installation.test_settings, manages_app=True, game=True),
    Scenario("java.auto_dependencies", "Check Java automatic setting prerequisites and stored toggle values", global_installation.dependencies, manages_app=True),
    Scenario("java.global_compatibility_skip", "Toggle and verify the saved Java compatibility-check preference", partial(global_installation.setting_toggle, key="IgnoreJavaCompatibility"), manages_app=True),
    Scenario("java.startup_skip_wizard", "Verify the persisted startup prompt preference", partial(global_installation.setting_toggle, key="IgnoreJavaWizard"), manages_app=True),
    Scenario("java.instance_memory_notice", "Check live memory advice, cancellation, sorted limits and inheritance", instance_memory_notice.exercise, manages_app=True),
    Scenario("java.instance_providers", "Compare instance compatibility filters across all four providers", partial(catalog_sources.instance_sources, case="providers"), manages_app=True),
    Scenario("java.instance_empty_recommendations", "Show every provider major without a Minecraft version", partial(catalog_sources.instance_sources, case="empty"), manages_app=True),
    Scenario("java.instance_missing_recommendations", "Recover from missing Minecraft metadata by clearing Recommended", partial(catalog_sources.instance_sources, case="missing"), manages_app=True),
    Scenario("java.pin_majors", "Merge pin rows, refresh and cancel an empty Detect result, and restart", catalog_sources.pin_majors, manages_app=True),
    Scenario("java.pin_browse", "Cancel, reject a non-executable file, and persist a Java pin from Browse", pins.browse, manages_app=True, game=True),
    Scenario("java.pin_detect", "Filter detected Java by major and save the selected pin automatically", partial(instance_detect.exercise, mode="pin"), manages_app=True, game=True),
    Scenario("java.pin_edit", "Resolve absolute, PATH and relative pins and cancel a draft", partial(pins.exercise, mode="edit"), manages_app=True),
    Scenario("java.pin_clear", "Clear a saved Java pin and restart", partial(pins.exercise, mode="clear"), manages_app=True),
    Scenario("java.pin_missing_warning", "Warn but save missing, non-executable and data-only bare pins", partial(pins.exercise, mode="missing"), manages_app=True),
    Scenario("java.downloader_failure", "Hold and fail metadata refresh and switch providers", catalog_sources.provider_failure, manages_app=True),
    Scenario("java.settings", "Find Java installation and executable controls", partial(catalog_sources.global_page, scenario=java.installation), manages_app=True),
    *(Scenario("instance_settings.quick_play_" + mode, "Exercise Quick Play " + mode + " in a tagged 1.20.1 world", quick_play.combined, manages_app=True, game=True)
      for mode in ("enable", "destination", "server", "world", "world_selection")),
    Scenario("instance_settings.hide_launcher", "Check legacy overrides, manual and automatic restoration on a split workspace", hide_launcher.exercise, manages_app=True, game=True),
    Scenario("launching.close_after_launch", "Check presentation and restoration on a real Minecraft client", hide_launcher.exercise, manages_app=True, game=True),
    Scenario("launcher_settings.minecraft_hide_launcher", "Check inherited launcher visibility and restore the original preference", hide_launcher.inherited, manages_app=True, game=True),
    Scenario("instance_settings.maximized", "Verify maximized settings and a real launch", window_maximized.combined, manages_app=True, game=True),
    Scenario("instance_settings.maximized_warning", "Verify modern and synthetic legacy compatibility warnings", window_maximized.combined, manages_app=True, game=True),
    Scenario("instance_settings.window_width", "Check both saved and live dimensions in one embedded launch", window_size.both_dimensions, manages_app=True, game=True),
    Scenario("instance_settings.window_height", "Check both saved and live dimensions in one embedded launch", window_size.both_dimensions, manages_app=True, game=True),
    *(Scenario("instance_settings.window_" + mode, "Verify embedded window geometry for " + mode,
               partial(window_layout_guards.exercise, mode=mode), manages_app=True, game=True)
      for mode in ("clamp", "multiple_tabs", "fullscreen")),
    Scenario("instance_settings.window_concurrent", "Keep the first client intact during a second launch", window_concurrent.exercise, manages_app=True, game=True),
    Scenario("instance_settings.command_variables", "Read all six static command variables with and without overrides", command_variables.exercise, manages_app=True),
    Scenario("instance_settings.help", "Check the official context Help URL and browser handoff", instance_help.exercise, manages_app=True),
    Scenario("instance_settings.open_global_minecraft", "Open global Minecraft settings and retarget to Java with an unsaved draft", partial(open_global.exercise, page="Minecraft"), manages_app=True),
    Scenario("instance_settings.open_global_java", "Open global Java settings and retarget to Minecraft with an unsaved draft", partial(open_global.exercise, page="Java"), manages_app=True),
    Scenario("instance_settings.legacy_override", "Verify the effective legacy online fixes flag in synthetic launch arguments",
             runtime_arguments.legacy, manages_app=True, game=True),
    Scenario("instance_settings.native_sdl_load", "Pass the custom SDL path to a Java fixture and verify the exact library is mapped",
             runtime_arguments.load_sdl, manages_app=True, game=True),
    Scenario("instance_settings.native_override_load", "Verify custom GLFW and OpenAL load in the disposable Minecraft JVM",
             real_game.native_libraries, manages_app=True, game=True),
    Scenario("instance_settings.native_override", "Verify effective native paths and custom environment passed to an instance wrapper",
             runtime_arguments.native_and_environment, manages_app=True, game=True),
    Scenario("instance_settings.environment_add", "Add, edit and remove an instance variable and verify Save and restart",
             runtime_parity.instance_environment, manages_app=True),
    Scenario("instance_settings.environment_clear", "Clear all synthetic variables, revert and save an empty override", environment_clear.exercise, manages_app=True),
    Scenario("instance_settings.settings", "Open per-instance game window overrides", instance_settings.minecraft, manages_app=True),
    Scenario("mod_loaders.download_all", "Download game files from Version without launching Minecraft", download_all.download_all, manages_app=True),
    Scenario("mod_loaders.open_minecraft_folder", "Open the created and existing Minecraft directories in Finder", version_folders.open_minecraft_folder, manages_app=True),
    Scenario("mod_loaders.open_libraries_folder", "Open instance-local libraries in Finder and reject a linked folder", version_folders.open_libraries_folder, manages_app=True),
    Scenario("mod_loaders.component_warnings", "Inspect selected component warning and error details", component_warnings.component_warnings, manages_app=True),
    Scenario("mod_loaders.move_component_down", "Reorder a component with Option+Down and Option+Up and verify the saved order", version_controls.move_component_down, manages_app=True),
    Scenario("mod_loaders.reinstall_disabled_loader", "Reinstall a disabled loader at the same version and verify that it is enabled", version_controls.reinstall_disabled_loader, manages_app=True),
    Scenario("mod_loaders.install_fabric", "Install Fabric from Version and verify both selection and persistence",
             partial(version_controls.install_loader, uid="net.fabricmc.fabric-loader", minecraft="1.20.1"), manages_app=True),
    Scenario("mod_loaders.install_quilt", "Install Quilt from Version and verify both selection and persistence",
             partial(version_controls.install_loader, uid="org.quiltmc.quilt-loader", minecraft="1.20.1"), manages_app=True),
    Scenario("mod_loaders.install_neoforge", "Install NeoForge from Version and verify both selection and persistence",
             partial(version_controls.install_loader, uid="net.neoforged", minecraft="1.21.1"), manages_app=True),
    Scenario("mod_loaders.install_liteloader", "Install LiteLoader from Version and verify both selection and persistence",
             partial(version_controls.install_loader, uid="com.mumfrey.liteloader", minecraft="1.12.2"), manages_app=True),
    Scenario("mod_loaders.change_loader_version", "Change the installed Fabric release and verify selection and persistence",
             partial(version_controls.install_loader, uid="net.fabricmc.fabric-loader", minecraft="1.20.1", change_version=True), manages_app=True),
    Scenario("mod_loaders.reload_components", "Reload the installed profile and recover from a malformed file", reload_components.reload_components, manages_app=True),
    Scenario("mod_loaders.open_version_page", "Reopen Version after an external edit and recover from malformed JSON",
             version_open.exercise, manages_app=True),
    Scenario("mod_loaders.conflicting_loaders", "Cancel, keep, disable or uninstall conflicting stock loaders", conflicting_loaders.conflicting_loaders, manages_app=True),
    Scenario("mod_loaders.recommend_lwjgl", "Check Minecraft-specific LWJGL recommendations and cancel", recommend_lwjgl.recommend_lwjgl, manages_app=True),
    Scenario("mod_loaders.filter_components", "Filter installed version components and restore the full profile", mod_loaders.filter_components, manages_app=True),
    Scenario("mod_loaders.refresh_minecraft_catalog", "Refresh Minecraft versions in both creation entry points", refresh_minecraft_catalog.refresh_minecraft_catalog, manages_app=True),
    Scenario("mod_loaders.picker", "Find Fabric, Forge and Quilt in the loader picker", mod_loaders.picker, manages_app=True),
    Scenario("modpacks.modrinth", "Install COBBLEVERSE 1.8.1 and verify managed IDs, components, bundled mod and indexed downloads after restart", live_archives.cobbleverse, manages_app=True),
    Scenario("modpacks.modrinth_trust_prompt", "Decline and approve bundled and external fallback files, then verify the reviewed bytes after restart", platform_archives.bundled, manages_app=True),
    Scenario("modpacks.modrinth_optional_mods", "Cancel or confirm Modrinth selections, approve a bundled file and verify enabled and disabled downloads", platform_archives.optional, manages_app=True),
    Scenario("modpacks.atlauncher_optional_mods", "Exercise recommendations, exclusive groups, warnings and share-code outcomes, then verify the installed files", atl_options.exercise, manages_app=True),
    Scenario("modpacks.atlauncher_dependencies", "Select a mod and its dependency, disable the dependency and verify cancellation leaves the library unchanged", atl_options.dependencies, manages_app=True),
    Scenario("modpacks.managed_modrinth_file", "Cancel and approve a local managed update with a bundled file and verify preserved saves", partial(mod_behavior.update_prompt, skip=False), manages_app=True),
    Scenario("modpacks.local_curseforge_import", "Reject an invalid manifest, import only local overrides and inspect saved references and remote denials", platform_archives.offline, manages_app=True),
    *(Scenario("modpacks.export_" + case, description, partial(platform_archives.platform,mode=mode), manages_app=True)
      for case,mode,description in (
          ("modrinth","modrinth","Inspect the Modrinth index and bundled overrides"),
          ("curseforge","curseforge","Explicitly include saved file IDs with the local override ZIP"),
          ("pack_metadata","metadata","Set author and version, verify metadata and no external IDs by default"),
          ("pack_overrides","overrides","Select a single override and inspect the resulting .mrpack"),
          ("instance_files","instance","Expand and reset individual selection, reject stale files and inspect the ZIP"))),
    Scenario("modpacks.archive_drag_drop", "Drop native files and HTTPS URLs, cancel drafts and verify both local formats after restart", external_packs.archives, manages_app=True),
    Scenario("modpacks.archive_drop_batch", "Ignore plain text and review a broken archive, ZIP and mrpack in order, verifying both imports after restart", external_packs.batch, manages_app=True),
    Scenario("modpacks.remote_modrinth_project", "Drop a Modrinth project link, check exact selection and cancel without installing", external_packs.project, manages_app=True),
    Scenario("workspace.link_modrinth", "Open a cold and running Sheep via LaunchServices and check invalid links", external_packs.links, manages_app=True),
    Scenario("modpacks.remote_import", "Cancel idle and downloading URLs, reject invalid and missing archives, import and verify a public pack", platform_archives.direct, manages_app=True),
    Scenario("modpacks.import_page", "Browse or enter archives in Create Instance, retry errors, cancel downloads, and verify imports after restart", import_page.exercise, manages_app=True),
    Scenario("modpacks.local_technic_import", "Reject a malformed Technic JAR, then import a native Technic pack and verify its loader and files",
             import_page.exercise_technic, manages_app=True),
    REAL_ARCHIVES,
    *ARCHIVE_CLIENTS,
    Scenario("modpacks.ftb_app_import", "Discover local FTB App instances, browse and filter, reject unsafe sources and verify copied files after restart", ftb_app_import.exercise, manages_app=True),
    *(Scenario(f"modpacks.{provider}_archive_roundtrip", f"Install a real {provider} pack, export ZIP and compare every game file by SHA-256 after restart",
               partial(live_archives.exercise, provider=provider), manages_app=True)
      for provider in ("modrinth", "atlauncher", "ftb", "technic")),
    Scenario("modpacks.export_instance_zip", "Cancel, export default contents, inspect the ZIP and reimport it", partial(archives.export, selection=False), manages_app=True),
    Scenario("modpacks.export_instance_selection", "Toggle each category and verify pack data, bin restrictions, options and saves", partial(archives.export, selection=True), manages_app=True),
    Scenario("modpacks.local_instance_zip_import", "Cancel, reject invalid files, import wrapped instance and verify fresh identity", partial(archives.local_import, mrpack=False), manages_app=True),
    Scenario("modpacks.local_mrpack_import", "Import a local Modrinth archive and verify index and overrides after restart", partial(archives.local_import, mrpack=True), manages_app=True),
    Scenario("modpacks.open_modrinth_catalog", "Open the Modrinth catalog and find search controls", modpacks.modrinth, manages_app=True),
    Scenario("modpacks.curseforge_notice", "Sheep only, check the unavailable notice", modpacks.curseforge_notice),
    Scenario("workspace.bundled_tab_icons", "Ignore local tab packs, restore grass and uploaded artwork and fall back from stale IDs", bundled_tabs.exercise, manages_app=True),
    Scenario("instance_management.details", "Check four folder glyph colors, six management icons, cancellation and restart", workspace.sidebar_details, manages_app=True),
    Scenario("workspace.application_icon", "Check Sheep icons, guest bundle, AppKit rendering and absence of backend status and retired controls", application_icon.exercise, manages_app=True),
    Scenario("workspace.library_icon", "Check library and General artwork in light and dark appearances", workspace.library_icon, manages_app=True),
    Scenario("workspace.clear_metadata", "Clear metadata, preserve other caches and reject a linked root", clear_metadata.exercise, manages_app=True),
    Scenario("workspace.library_background_menu", "Open the pane menu, cancel instance creation and persist only a confirmed empty group", library_actions.exercise, manages_app=True),
    Scenario("workspace.new_tab", "Sheep only, open and close a second library tab", workspace.new_tab),
    Scenario("instance_management.group_remove_icon", "Hide group icon removal and retain saved built-in artwork across restart", group_icon.remove, manages_app=True),
    Scenario("instance_management.group_change_icon", "Hide group icon customization and retain saved custom artwork across restart", group_icon.exercise, manages_app=True),
    Scenario("instance_management.creation_root", "Choose a configured instance folder and verify fallback and persistence", creation_root.exercise, manages_app=True),
    Scenario("instance_management.create_template", "Check creation with and without an instance template", create_template.exercise, manages_app=True),
    Scenario("instance_management.creation_icon", "Choose and cancel creation icons, reject stale custom artwork and verify persisted choices", creation_icon.exercise, manages_app=True),
    Scenario("instance_management.custom_icon", "Cancel selection, import a PNG, reject duplicate and persist use", partial(custom_icon.exercise, remove=False), manages_app=True),
    Scenario("instance_management.remove_custom_icon", "Trash an installed custom icon and preserve the original", partial(custom_icon.exercise, remove=True), manages_app=True),
    Scenario("instance_management.delete_fallback", "Require distinct confirmation after failed Trash and recheck tagged identity", delete_fallback.exercise, manages_app=True),
    Scenario("instance_management.undo_trash", "Undo Trash and verify group, shortcut, save and instance after restart", undo_trash.exercise, manages_app=True),
    Scenario("instance_management.keyboard_navigation", "Navigate library rows and groups, then restart", keyboard_navigation.exercise, manages_app=True),
    Scenario("instance_management.keyboard_context", "Open and dismiss the menu of the keyboard-focused card", keyboard_navigation.context, manages_app=True),
    Scenario("instance_management.restore_selection", "Remember the last explicit instance ID, preserve separate panes and clear a missing selection", restore_selection.exercise, manages_app=True),
    Scenario("instance_management.copy", "Copy files with independent metadata, playtime and saves", partial(copy.exercise, mode="files"), manages_app=True),
    Scenario("instance_management.copy_content", "Exclude saves, mods, config and playtime", partial(copy.exercise, mode="selective"), manages_app=True),
    Scenario("instance_management.copy_group", "Set a new group and exercise Sheep's palette and icon picker", partial(copy.exercise, mode="group"), manages_app=True),
    Scenario("instance_management.copy_hard_link", "Hard-linked mods with private saves", partial(copy.exercise, mode="hard"), manages_app=True),
    Scenario("instance_management.copy_symbolic_link", "Symlinked mods with private saves", partial(copy.exercise, mode="symbolic"), manages_app=True),
    Scenario("instance_management.copy_reflink", "Clone an instance on the APFS guest", partial(copy.exercise, mode="clone"), manages_app=True),
    Scenario("instance_management.shortcut", "Create a desktop app, verify ownership and stale Sheep activation", partial(shortcut.exercise, mode="desktop"), manages_app=True),
    Scenario("instance_management.shortcut_target", "Write a server Quick Play shortcut without connecting", partial(shortcut.exercise, mode="target"), manages_app=True),
    Scenario("instance_management.shortcut_options", "Pin a saved account and preserve the default", partial(shortcut.exercise, mode="options"), manages_app=True),
    Scenario("instance_management.shortcut_delete", "Cancel, then delete an instance and verify registered shortcut cleanup", partial(shortcut.exercise, mode="delete"), manages_app=True),
    Scenario("instance_management.shortcut_launch", "Start Minecraft through the saved shortcut and exit from the title screen", partial(shortcut.exercise, mode="launch"), manages_app=True, game=True),
    Scenario("instance_management.shortcut_world", "Create a disposable world and reopen it via Quick Play", partial(shortcut.exercise, mode="world"), manages_app=True, game=True),
    Scenario("instance_management.shortcut_secondary", "Launch with the other saved account without changing the default", partial(shortcut.exercise, mode="secondary"), manages_app=True, game=True),
    Scenario(RENAME.id, RENAME.description, partial(library.rename_folder, physical=False), manages_app=True),
)


def select(names, *, accounts_only=False, offline=False):
    if offline:
        return (RENAME,)
    if accounts_only:
        return (SESSION,)
    if not names:
        raise ValueError("Select a feature with --scenario or use --accounts")
    choices = {c.id for c in CASES}
    names = set(names)
    live = {"accounts.skin_apply", "accounts.skin_reset"}
    if names & live:
        if names - live - {SESSION.id}:
            raise ValueError("Run the live skin checks separately from other scenarios")
        names.update(live)
    if "accounts.instance_profile" in names:
        names.update(case for case in choices if case.startswith("accounts.instance_profile_"))
    if "shortcuts" in names:
        names.remove("shortcuts")
        names.update(case for case in choices if case.startswith("instance_management.shortcut"))
    unknown = names - choices - {name.split(".")[0] for name in choices}
    if unknown:
        raise ValueError("Unknown scenario or area: " + ", ".join(sorted(unknown)))
    explicit_only = (*CHOOSER, *MOVES, *ACCOUNT_OPT_IN, REAL_ARCHIVES, *ARCHIVE_CLIENTS)
    return tuple(c for c in CASES if c is SESSION or c.id in names or
                 (c not in explicit_only and c.id.split(".")[0] in names))


def exercise_app(ui, case):
    app = "sheep"
    if case.manages_app:
        case.action(ui, app)
        return
    if case is RENAME:
        if case.action(ui, app) != rename.NEW_NAME:
            raise AssertionError("Unexpected persisted display name")
        return
    ui.launch(app)
    if case.id in ("launcher_settings.general", "workspace.new_tab"):
        ui.ax(app).get_by_id("instance/Seed", name=rename.ORIGINAL_NAME).wait_until_visible(45)
    else:
        ui.wait(rename.ORIGINAL_NAME, timeout=45)
    case.action(ui, app)
    ui.capture(f"{case.id}-{app}")
    ui.stop(app, menu=False)


def run_suite(ui, cases, *, authenticated, record):
    if record:
        from checklist import update
    session = SESSION
    app = "sheep"
    if authenticated and (not cases or cases[0] is not session):
        raise ValueError("Signed-in runs must start with the account check")
    if record and not authenticated:
        raise ValueError("Only signed-in runs may record results")
    with accounts.preserve_default(ui) if authenticated else nullcontext():
        failures = []
        for case in cases:
            print(f"RUN {case.id}", flush=True)
            outcome = "Passed"
            try:
                if case is session:
                    accounts.verify_profiles(ui, remember=True)
                    ui.shell('cd "$HOME/SheepQA" && /bin/bash runtime/guest.sh sheep reset')
                    case.action(ui)
                else:
                    if case.game and getattr(ui, "qa_rate_limited", False):
                        raise RuntimeError("Skipping another game launch after a confirmed authentication rate limit.")
                    exercise_app(ui, case)
            except (AssertionError, RuntimeError, TimeoutError) as error:
                failures.append(f"{case.id}/{app}")
                result = "Failed" if isinstance(error, AssertionError) else "Blocked"
                if outcome != "Failed":
                    outcome = result
                print(f"{result.upper()} {case.id} ({app}): {error}", flush=True)
                if record:
                    update(case.id, outcome)
                if case is session:
                    raise
                ui.capture(f"{case.id}-{app}-failure")
                if ui.process and ui.process.poll() is None:
                    try:
                        ui.key("esc")
                        ui.stop(app, menu=False)
                    except Exception as cleanup:
                        raise RuntimeError(f"{case.id}/{app}: {error}. Could not close the app safely: {cleanup}") from error
                ui.process = None
            except Exception:
                if record:
                    update(case.id, "Blocked")
                raise
            if authenticated and case is not session:
                # Stop even after a failed interaction if the selected profile changed.
                try:
                    accounts.verify_profiles(ui)
                except Exception:
                    if record:
                        update(session.id, "Blocked")
                        if outcome == "Passed":
                            update(case.id, "Blocked")
                    raise
            if record:
                update(case.id, outcome)
            if outcome == "Passed":
                print(f"PASS {case.id}", flush=True)
        if failures:
            raise RuntimeError("Incomplete scenarios: " + ", ".join(failures))
