# Launcher and workspace

| ID | Behavior | Prism | Sheep | Implementation | Verification |
| --- | --- | --- | --- | --- | --- |
| workspace.main_window | Open the main library window and navigate to launcher settings | `ui/MainWindow.cpp` | `gpui/main.rs`, `gpui/keybindings.rs` · Open Settings with ⌘, | Present | Not run |
| workspace.library_background_menu | Open New Instance or New Group from the library background and confirm an empty group | `ui/MainWindow.cpp` · Background creation; standalone empty groups are specific to Sheep. | `gpui/workspace/view/library_menu.rs`, `gpui/workspace/creation_window.rs`, `sheep/Library.cpp` · The library pane keeps its appearance when Shift+F10 becomes available through keyboard focus. | Different | Not run |
| workspace.close_window | Close the current launcher or auxiliary window | `Application.cpp` | `gpui/main.rs` | Present | Not run |
| workspace.quit | Quit with Settings open and reopen the launcher | `ui/MainWindow.cpp` | `gpui/main.rs`, `gpui/macos.m` | Present | Passed 2026-12-17 |
| workspace.window_geometry | Restore main-window position and size on startup | `Application.cpp` | — | Missing | Not run |
| workspace.status_bar | Show or hide the main-window status bar | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.instance_toolbar | Show or hide the instance actions toolbar | `ui/MainWindow.cpp` | `gpui/workspace/view/instance_sidebar.rs` · Sheep has a separate sidebar toggle and no movable toolbar. | Unavailable | Not run |
| workspace.news_toolbar | Show or hide the news toolbar | `ui/MainWindow.cpp` | — Sheep uses workspace panes and native menus. | Unavailable | Not run |
| workspace.lock_toolbars | Lock movable launch and instance toolbars | `ui/MainWindow.cpp` | — Sheep uses workspace panes and native menus. | Unavailable | Not run |
| workspace.theme_menu | Select a theme through the main-window View menu | `ui/MainWindow.cpp` | `gpui/workspace/preferences/appearance.rs` · Theme selector is in Settings | Partial | Not run |
| workspace.cat_background | Toggle the installed cat background from the main toolbar | `ui/MainWindow.cpp` | — Sheep does not include the Prism cat artwork or controls. | Unavailable | Not run |
| workspace.cat_easter_egg | Toggle rainbow toolbar styles with the Konami code | `KonamiCode.cpp`, `ui/MainWindow.cpp` | — Sheep does not include this toolbar effect. | Unavailable | Not run |
| workspace.news_headline | Display the current launcher news headline and open its link | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.news_listing | Open the launcher’s news list from the main window | `ui/dialogs/NewsDialog.cpp` | — | Missing | Not run |
| workspace.help_wiki | Open the project wiki from the Help menu | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.help_bug_report | Open the project bug tracker from the Help menu | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.help_discord | Open the project Discord from the Help menu | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.help_matrix | Open the project Matrix community from the Help menu | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.help_reddit | Open the project subreddit from the Help menu | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.about | Open the build, credits and license information dialog | `ui/dialogs/AboutDialog.cpp` | — | Missing | Not run |
| workspace.launcher_log | Open the launcher’s own application log | `ui/ViewLogWindow.cpp` | — | Missing | Not run |
| workspace.clear_metadata | Retry a failed backend connection, clear cached metadata silently and show a dialog on failure | `ui/MainWindow.cpp`, `net/HttpMetaCache.cpp` | `gpui/workspace/view/library_menu.rs`, `gpui/workspace/view.rs`, `sheep/main.cpp`, `net/HttpMetaCache.cpp` · Only the meta base is cleared to preserve offline libraries and assets. | Different | Passed 2026-12-15 |
| workspace.launcher_data_folder | Open the launcher data folder from the main window | `ui/MainWindow.cpp` | `gpui/workspace/preferences/launcher.rs` · Opens the workspace root from Settings | Partial | Not run |
| workspace.instances_folder | Open the instances root folder from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.central_mods_folder | Open the central mods folder from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.skins_folder | Open the skins folder from the main window | `ui/MainWindow.cpp` | `gpui/workspace/account_window/wardrobe.rs` · Opens from the wardrobe | Partial | Not run |
| workspace.icons_folder | Open the instance icons directory from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.launcher_logs_folder | Open the launcher logs directory from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.java_folder | Open the managed Java directory from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.widget_theme_folder | Open the widget theme directory from the main window | `ui/MainWindow.cpp` | `gpui/workspace/preferences/themes.rs` · Theme folder workflow is in Settings | Partial | Not run |
| workspace.icon_theme_folder | Open the icon theme directory from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.cat_pack_folder | Open the cat-pack directory from the main window | `ui/MainWindow.cpp` | — Sheep does not include the Prism cat artwork or controls. | Unavailable | Not run |
| workspace.templates_folder | Open the instance templates directory from the main window | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.check_updates | Manually check for launcher updates on builds with an updater | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.install_update | Review and install an available launcher upgrade | `updater/MacSparkleUpdater.mm` | — | Missing | Not run |
| workspace.first_run_language | Select a launcher language during initial setup | `ui/setupwizard/LanguageWizardPage.cpp` | `gpui/workspace/preferences/language.rs` · Language selection is in Settings | Partial | Not run |
| workspace.first_run_java | Choose or configure Java during initial setup | `ui/setupwizard/JavaWizardPage.cpp` | `gpui/workspace/preferences/runtime.rs` · Java setup is in Settings | Partial | Not run |
| workspace.first_run_automatic_java | Choose automatic Java management during initial setup | `ui/setupwizard/AutoJavaWizardPage.cpp` | `gpui/workspace/preferences/runtime.rs` · Java management is in Settings | Partial | Not run |
| workspace.first_run_appearance | Choose appearance during initial setup when theme settings need attention | `Application.cpp` | `gpui/workspace/preferences/appearance.rs` · Appearance is in Settings | Partial | Not run |
| workspace.first_run_paste | Migrate an obsolete paste-service setting during startup setup | `ui/setupwizard/PasteWizardPage.cpp` | — | Missing | Not run |
| workspace.first_run_account | Offer Microsoft sign-in during initial setup | `ui/setupwizard/LoginWizardPage.cpp` | `gpui/workspace/account_window.rs` · Sign-in is available through the account manager | Partial | Not run |
| workspace.cli_help | Print command-line help and exit | `Application.cpp` | — | Missing | Not run |
| workspace.cli_version | Print the launcher version and exit | `Application.cpp` | — | Missing | Not run |
| workspace.cli_data_dir | Set the launcher data directory with a command-line option | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/sheep.rs` Refuses foreign launcher data. | Different | Not run |
| workspace.cli_launch | Launch a specified instance ID from the command line | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/sheep.rs` | Present | Not run |
| workspace.cli_server | Join a given server alongside a command-line launch | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/sheep.rs` | Present | Not run |
| workspace.cli_world | Join a given local world alongside a command-line launch | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/sheep.rs` | Present | Not run |
| workspace.cli_profile | Choose the account profile for a command-line launch | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/sheep.rs` Requires a unique exact name. | Different | Not run |
| workspace.cli_offline | Use an offline player name for a command-line launch | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/sheep.rs` | Present | Not run |
| workspace.cli_show_window | Show the main window alongside a command-line launch | `Application.cpp` | — | Missing | Not run |
| workspace.cli_show_instance | Open a specified instance window from the command line | `Application.cpp` | — | Missing | Not run |
| workspace.cli_import | Accept a local path or URL through the import flag or a positional argument | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/creation/archive_import.rs`, `gpui/main.rs`, `gpui/workspace/resource_target.rs` Local paths and supported links only. | Different | Not run |
| workspace.cli_alive | Write a marker after startup when requested on the command line | `Application.cpp` | — | Missing | Not run |
| workspace.cli_path | Install the launcher as a PATH command on macOS | `ui/MainWindow.cpp` | — | Missing | Not run |
| workspace.open_file_event | Import a supported resource opened through the operating system | `Application.cpp` | `gpui/main.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/creation/archive_import.rs`, `gpui/workspace/resource_target.rs`, `gpui/workspace/view/resource_target.rs`, `sheep/InstanceContent.cpp` Queues local resources and packs. Archive requests use the shared Import form. The source and chosen resource destination are revalidated before import. | Different | Passed 2026-12-15 |
| workspace.drop_resource | Accept an externally dropped resource in the library for import | `ui/instanceview/InstanceView.cpp` | — | Missing | Not run |
| workspace.link_modrinth | Handle a modrinth://modpack/ link from the operating system | `Application.cpp`, `ui/MainWindow.cpp` | `gpui/main.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/creation.rs` Selects the exact linked project before confirmation. | Present | Passed 2026-12-15 |
| workspace.link_curseforge | Handle a CurseForge install link from the operating system | `ui/MainWindow.cpp` | — Only local ZIP import is supported. | Unavailable | Not run |
| workspace.link_launcher_import | Handle a launcher protocol import URL | `ui/MainWindow.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/creation/archive_import.rs`, `gpui/main.rs`, `gpui/workspace/resource_target.rs` Sheep registers its own scheme and accepts HTTPS archive targets. | Different | Not run |
| workspace.bundled_tab_icons | Ignore local tab packs, restore grass and uploaded artwork, and fall back from stale keys | — | `gpui/workspace/tab_icons.rs`, `gpui/workspace/sheep.rs`, `gpui/workspace/view.rs` | Different | Not run |
| workspace.application_icon | Verify the app icon variants, absence of the backend label and retired Prism controls | `Application.cpp`, `ui/MainWindow.cpp`, `ui/widgets/AppearanceWidget.cpp`, `ui/pages/modplatform/legacy_ftb/Page.cpp` | `gpui/macos.rs`, `gpui/macos.m`, `gpui/workspace/view.rs` · Switching the Dock to dark icons remains unverified. | Different | Passed 2026-12-15 |
| workspace.library_icon | Dock artwork on library tabs, in library pane headers, and in General, plus a plain Java glyph in light and dark modes | `ui/MainWindow.cpp`, `Application.cpp` · Static application logo | `gpui/workspace/view.rs`, `gpui/workspace/panes/header.rs`, `gpui/icons.rs`, `gpui/macos/dock_icon.rs` · Library and game pane icons use the same dimensions and retain their own artwork. | Different | Not run |
| workspace.new_tab | Open a new library tab | — | `gpui/workspace/tabs.rs`, `gpui/workspace/view.rs` | Different | Passed 2026-12-15 |
| workspace.select_tab | Switch directly to a library or game tab | — | `gpui/workspace/view.rs` | Different | Not run |
| workspace.next_tab | Select the next workspace tab | — | `gpui/workspace.rs` | Different | Not run |
| workspace.previous_tab | Select the previous workspace tab | — | `gpui/workspace.rs` | Different | Not run |
| workspace.rename_tab | Give a workspace tab a custom name | — | `gpui/workspace.rs` | Different | Not run |
| workspace.close_tab | Close a workspace tab from its close control or keyboard action | — | `gpui/workspace.rs`, `gpui/workspace/view.rs` Remaining tabs stay visible as the strip shrinks. | Different | Not run |
| workspace.reorder_tab | Reorder workspace tabs by dragging them | — | `gpui/workspace/view/tab_motion.rs`, `gpui/workspace/view.rs` A faint placeholder appears with the expanded drag preview. The returning preview hands off to the fully opaque tab in its slot. | Different | Not run |
| workspace.tab_preview | Preview a tab by hovering over it in the tab strip | — | `gpui/workspace/view/tab_preview.rs` | Different | Not run |
| workspace.focus_tab_bar | Focus the tab bar from the launcher or the game with the configured shortcut | — | `gpui/workspace.rs` | Different | Not run |
| workspace.inactive_window_appearance | Dim sidebars and headers on window deactivation and restore them on activation | — | `gpui/workspace/theme.rs`, `gpui/workspace/view.rs`, `gpui/workspace/preferences.rs` Tabs and tab bar controls dim when the launcher loses focus. The tab bar background and pane headers retain their colors. | Different | Not run |
| workspace.caret_blink | Fit the insertion caret to the text, fade it in and out across fields, restart on edits and hide for selection and blur | `ui/instanceview/InstanceDelegate.cpp`, `ui/pages/instance/NotesPage.cpp` Qt manages the caret. | `gpui/workspace/input.rs`, `gpui/workspace/input/caret.rs` Sheep uses the active theme’s accent text color, shares fade timing across its text fields and keeps the caret steady with reduced motion. | Different | Not run |
| workspace.command_palette | Open the searchable command palette and run a command | — | `gpui/workspace/palette.rs` | Different | Not run |
| workspace.shortcut_record | Record or replace a workspace shortcut | — | `gpui/workspace.rs` | Different | Not run |
| workspace.shortcut_reset | Reset a workspace shortcut to its default | — | `gpui/workspace.rs` | Different | Not run |
| workspace.split_left | Split the focused pane and open a library pane on the left | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.split_right | Split the focused pane and open a library pane on the right | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.split_up | Split the focused pane and open a library pane above | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.split_down | Split the focused pane and open a library pane below | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.split_auto | Split a pane along its larger dimension | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.focus_pane_click | Focus a pane by interacting with it | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.focus_pane_direction | Focus the adjacent pane in a chosen direction | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.next_pane | Cycle focus to the next pane | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.previous_pane | Cycle focus to the previous pane | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.back | Return to the previously focused workspace pane | — | `gpui/workspace/tabs.rs` | Different | Not run |
| workspace.forward | Go forward through workspace pane focus history | — | `gpui/workspace/tabs.rs` | Different | Not run |
| workspace.move_pane | Swap the focused pane with its neighbor in a chosen direction | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.move_pane_to_tab | Move the focused pane into a new tab | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.resize_pane_drag | Resize neighboring panes by dragging a divider | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.resize_pane_keyboard | Resize the focused pane with directional commands | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.balance_panes | Reset split pane proportions to a balanced layout | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.zoom_pane | Zoom the focused pane and restore the previous layout | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.close_pane | Close only the focused pane | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.close_other_panes | Close the other panes in the current tab | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.game_pane | Display and interact with the Minecraft process in a workspace pane | — | `gpui/game_window_agent.m` | Different | Not run |
| workspace.game_sidebar | Toggle the sidebar alongside a game pane | — | `gpui/workspace/view/instance_sidebar.rs` | Different | Not run |
| workspace.concurrent_game_panes | Display multiple running game panes in the same workspace | — | `gpui/workspace/panes.rs` | Different | Not run |
| workspace.fullscreen | Use the macOS full-screen window controls | `ui/MainWindow.cpp` | `gpui/workspace/view.rs` | Present | Not run |
| workspace.fullscreen_tab_bar | Reveal the workspace tabs and controls while in full screen | — | `gpui/workspace/view.rs` | Different | Not run |
| workspace.macos_only | Run the launcher on Windows or Linux | `Application.cpp` | `gpui/main.rs` · Sheep workspace requires macOS | Unavailable | Not run |
| workspace.open_workspace_folder | Open the Sheep workspace folder from Settings | — | `gpui/workspace/preferences/launcher.rs` | Different | Not run |
| workspace.select_pane_tab_strip | Pick a particular pane from the icons on a split tab | — | `gpui/workspace/view.rs` | Different | Not run |
| workspace.migrate_polymc | Migrate data from a previous PolyMC installation | `Application.cpp`, `DataMigrationTask.cpp` | `Application.cpp` The headless backend skips startup migration. | Unavailable | Not run |
| workspace.migrate_multimc | Offer startup migration from MultiMC | `Application.cpp`, `DataMigrationTask.cpp` | `Application.cpp` Disabled for the backend. | Unavailable | Not run |
| workspace.external_update | Review a release with the external updater | `ui/dialogs/UpdateAvailableDialog.ui` | — | Missing | Not run |
| workspace.release_selection | Pick a specific release in Prism Updater | `updater/prismupdater/SelectReleaseDialog.ui` | — | Missing | Not run |
| workspace.network_failure | Inspect the URL and cause of a failed download | `ui/dialogs/NetworkJobFailedDialog.cpp` | `sheep/InstanceDownloads.cpp` Task errors only. | Partial | Not run |
| workspace.copy_failed_url | Copy an individual failed download URL | `ui/dialogs/NetworkJobFailedDialog.cpp` | — | Missing | Not run |
| workspace.network_retry | Retry or abort a failed network job interactively | `net/NetJob.cpp` | `sheep/ModrinthRequest.h` Interactive Qt retries are disabled. | Unavailable | Not run |
| workspace.env_data_root | Select the launcher data root with an environment variable | `Application.cpp` | `gpui/backend.rs` Sheep accepts an absolute SHEEP_DATA_DIR for the backend. | Different | Not run |
| workspace.portable_data | Use the portable installation marker and data folder on supported non-macOS platforms | `Application.cpp` | — | Unavailable | Not run |
| workspace.activate_existing | Activate an existing launcher on a second invocation for the same data root | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/main.rs`, `sheep/main.cpp` One owner per canonical data directory across versions. | Different | Passed 2026-12-15 |
| workspace.forward_import | Forward an import request to the running application | `Application.cpp`, `ui/MainWindow.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/workspace/creation/archive_import.rs`, `gpui/main.rs`, `gpui/workspace/creation.rs`, `sheep/main.cpp` Archives use the shared Import form. Modrinth links select the exact linked project. | Different | Passed 2026-12-15 |
| workspace.forward_launch_validation | Reject invalid forwarded launches and retain diagnostics | `Application.cpp`, `LaunchController.cpp` | `gpui/workspace/open_request.rs`, `gpui/workspace.rs`, `sheep/LaunchSession.cpp` | Different | Passed 2026-12-15 |
| workspace.forward_launch | Forward an instance launch with server, world or profile to an existing process | `Application.cpp` | `gpui/backend/shortcut.rs`, `gpui/workspace/open_request.rs`, `gpui/main.rs`, `sheep/main.cpp` One owner per canonical data directory across versions. | Different | Failed 2026-12-15 |
