# Launching and live console

| ID | Behavior | Prism | Sheep | Implementation | Verification |
| --- | --- | --- | --- | --- | --- |
| launching.launch_control | Show Launch and Edit in the action list for the selected instance | `ui/MainWindow.cpp` | `gpui/workspace/view/instance_sidebar.rs` | Present | Passed 2026-12-15 |
| launching.launch_availability | Enable the Launch control for an eligible selected instance and disable or hide it with no selection | `ui/MainWindow.cpp` | `gpui/workspace/view/instance_sidebar.rs` | Present | Not run |
| launching.activate_card | Launch an instance by activating its library card | `ui/MainWindow.cpp` | `gpui/workspace/view.rs` | Present | Not run |
| launching.edit_on_activate | Open the instance editor instead of launching when the double-click preference is enabled | `ui/MainWindow.cpp` | `gpui/workspace/view.rs` | Present | Not run |
| launching.online | Launch with the active licensed Microsoft Minecraft account | `LaunchController.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.offline | Explicitly launch offline with a chosen player name | `minecraft/MinecraftInstance.cpp`, `LaunchController.cpp`, `minecraft/auth/AuthSession.cpp`, `minecraft/MinecraftLoadAndCheck.cpp`, `minecraft/ComponentUpdateTask.cpp`, `meta/BaseEntity.cpp` | `gpui/workspace/instance_actions.rs`, `gpui/workspace/launch_account.rs`, `sheep/LaunchSession.cpp`, `LaunchController.cpp`, `minecraft/MinecraftLoadAndCheck.cpp`, `minecraft/ComponentUpdateTask.cpp`, `meta/BaseEntity.cpp` · Uses the saved license and profile UUID with a temporary name. | Present | Passed 2026-12-15 |
| launching.offline_name | Validate or cancel a temporary offline name | `ui/dialogs/ChooseOfflineNameDialog.cpp`, `LaunchController.cpp` | `gpui/workspace/view.rs`, `gpui/workspace/launch_account.rs`, `sheep/Accounts.cpp` · Sheep requires 3–16 ASCII letters, digits or underscores and never remembers the last choice. | Different | Passed 2026-12-15 |
| launching.demo | Launch Minecraft in demo mode | `LaunchController.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.no_account_prompt | Offer Microsoft sign-in when no eligible account is available | `LaunchController.cpp` | `gpui/workspace.rs`, `gpui/workspace/account_window/session.rs` · Accepting starts sign-in directly. Launch again after enrollment. | Different | Passed 2026-12-15 |
| launching.account_reauth | Offer reauthentication after expiration or refresh errors | `LaunchController.cpp`, `ui/dialogs/MSALoginDialog.cpp` | `LaunchController.cpp`, `sheep/LaunchSession.cpp`, `sheep/Accounts.cpp`, `gpui/workspace/sheep.rs`, `gpui/workspace/account_window/session.rs` · Sign in with the same profile and launch again explicitly. | Different | Passed 2026-12-15 |
| launching.quick_play_world | Start the instance and join a selected local world | `ui/pages/instance/WorldListPage.cpp` | `gpui/workspace/editor/content.rs` | Present | Not run |
| launching.quick_play_server | Start the instance and join a selected multiplayer server | `ui/pages/instance/ServersPage.cpp` | `gpui/workspace/editor/content.rs` | Present | Not run |
| launching.validation | Fail launch with an actionable error when required instance files, dependencies or settings are invalid | `LaunchController.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.download_failures | Show each failed launch download with its file, URL and reason, and copy the diagnostics | `net/NetJob.cpp`, `ui/dialogs/NetworkJobFailedDialog.cpp` | `net/NetJob.cpp`, `sheep/LaunchSession.cpp`, `gpui/workspace/view/download_failure.rs` · Sheep shows terminal failures and offers per-file URL and full report copy. Prism offers Retry and copies selected URLs. | Different | Passed 2026-12-15 |
| launching.prepare | Download and prepare Minecraft libraries, assets and metadata before starting the process | `minecraft/MinecraftInstance.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.progress | Show aggregate progress and status during launch preparation | `ui/dialogs/ProgressDialog.cpp`, `net/NetJob.cpp` | `sheep/LaunchSession.cpp`, `gpui/workspace/view/launch_progress.rs` · Sheep embeds progress in the game pane. | Different | Passed 2026-12-15 |
| launching.cancel | Cancel a launch from its progress UI | `LaunchController.cpp`, `ui/dialogs/ProgressDialog.cpp` | `gpui/workspace/view.rs`, `gpui/workspace/instance_actions.rs` | Present | Passed 2026-12-15 |
| launching.prevent_duplicate | Prevent a second process for an instance that is already running | `Application.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.running_status | Indicate which instances are running and update the controls when they exit | `ui/MainWindow.cpp` | `gpui/workspace/instance_actions.rs` | Present | Not run |
| launching.show_running | Return to an already running instance from its library entry | — | `gpui/workspace/instance_actions.rs` | Different | Not run |
| launching.stop | Stop a running instance using launcher controls | `Application.cpp` | `gpui/workspace/instance_actions.rs` | Present | Not run |
| launching.stop_confirmation | Ask users to confirm forcibly stopping a running instance | `LaunchController.cpp` | `gpui/workspace/instance_actions.rs`, `gpui/workspace/view.rs`, `gpui/workspace.rs` | Present | Passed 2026-12-15 |
| launching.restart | Restart a running instance from its instance window | `ui/InstanceWindow.cpp` | — | Missing | Not run |
| launching.background_launch | Keep launcher usable while the Minecraft process runs | `Application.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.failure | Show a launch failure and its reason | `LaunchController.cpp` | `gpui/workspace/sheep.rs` | Present | Not run |
| launching.console_open | Open the instance’s live launcher and game output | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` | Present | Not run |
| launching.console_show_on_launch | Open the live console automatically at launch when configured | `LaunchController.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.console_show_on_error | Open the live console after a failed launch or crash when configured | `ui/InstanceWindow.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.console_auto_close | Close the live console after successful game exit when configured | `ui/InstanceWindow.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.console_copy | Copy live console text to the clipboard | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` | Present | Not run |
| launching.console_clear | Clear the live console buffer | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` | Present | Not run |
| launching.console_bottom | Jump to the end of live console output | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` · Enabling Follow jumps to the latest line | Partial | Not run |
| launching.console_follow | Toggle following of new live console output | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` | Present | Not run |
| launching.console_search | Search live console text and navigate between matches | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` · Find Next only | Partial | Not run |
| launching.console_wrap | Toggle wrapping in the live console | `ui/pages/instance/LogPage.cpp` | — | Missing | Not run |
| launching.console_colors | Toggle message coloring in the live console | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor/live_console.rs` | Present | Not run |
| launching.console_upload | Upload the live console log to the configured paste service | `ui/pages/instance/LogPage.cpp`, `ui/GuiUtil.cpp` | `gpui/workspace/editor/live_console/upload.rs`, `sheep/InstanceUpload.cpp` · Uses the archived upload limit instead of truncating oversized pastes. | Different | Passed 2026-12-15 |
| launching.console_limits | Apply line limits and overflow behavior to the live console | `ui/pages/instance/LogPage.cpp` | `gpui/launch/console.rs` | Present | Not run |
| launching.profiler | Pause launch for an attached profiler and let the user proceed | `LaunchController.cpp` | — | Missing | Not run |
| launching.console_font | Change the live console font and font size | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` | Present | Not run |
| launching.close_after_launch | Hide the launcher when the game starts if configured | `ui/widgets/MinecraftSettingsWidget.cpp`, `minecraft/MinecraftInstance.cpp`, `minecraft/launch/LauncherPartLaunch.cpp` | `sheep/LaunchSession.cpp`, `sheep/InstanceSettings.cpp`, `gpui/workspace/editor/settings.rs`, `gpui/workspace/preferences.rs`, `gpui/workspace/view.rs`, `gpui/workspace.rs` Sheep hides launcher controls after the embedded client appears and offers Show Launcher in the same window. | Different | Passed 2026-12-15 |
| launching.quit_after_game | Quit the launcher when the game stops if configured | `Application.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.subtask_progress | Show active subtasks with byte progress or an indeterminate indicator and remove completed rows | `ui/widgets/SubTaskProgressBar.cpp`, `ui/dialogs/ProgressDialog.cpp`, `net/Request.cpp` | `sheep/LaunchSession.cpp`, `gpui/workspace/view/launch_progress.rs` | Present | Passed 2026-12-15 |
| launching.progress_failure | Clear launch progress on failure and show the failure reason | `ui/dialogs/ProgressDialog.cpp`, `LaunchController.cpp` | `sheep/LaunchSession.cpp`, `gpui/workspace/sheep.rs` | Present | Passed 2026-12-15 |
