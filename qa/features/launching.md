# Launching and live console

| ID | Behavior | Prism | Sheep | Implementation | Verification |
| --- | --- | --- | --- | --- | --- |
| launching.launch_control | Show Launch and Edit in the action list for the selected instance | `ui/MainWindow.cpp` | `gpui/workspace/view/instance_sidebar.rs` | Present | Passed 2026-12-15 |
| launching.launch_availability | Enable the Launch control for an eligible selected instance and disable or hide it with no selection | `ui/MainWindow.cpp` | `gpui/workspace/view/instance_sidebar.rs` | Present | Not run |
| launching.activate_card | Launch an instance by activating its library card | `ui/MainWindow.cpp` | `gpui/workspace/view.rs` | Present | Not run |
| launching.edit_on_activate | Open the instance editor instead of launching when the double-click preference is enabled | `ui/MainWindow.cpp` | `gpui/workspace/view.rs` | Present | Not run |
| launching.online | Launch with the active licensed Microsoft Minecraft account | `LaunchController.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.offline | Explicitly launch offline with a chosen player name | `LaunchController.cpp` | — | Missing | Not run |
| launching.demo | Launch Minecraft in demo mode | `LaunchController.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.no_account_prompt | Offer account enrollment before proceeding without an eligible account | `LaunchController.cpp` | `gpui/workspace.rs` · Account manager is separately accessible | Partial | Not run |
| launching.account_reauth | Prompt for Microsoft reauthentication after account expiration or refresh errors | `LaunchController.cpp` | `gpui/workspace/sheep.rs` · Reports account failure and provides account management separately | Partial | Not run |
| launching.quick_play_world | Start the instance and join a selected local world | `ui/pages/instance/WorldListPage.cpp` | `gpui/workspace/editor/content.rs` | Present | Not run |
| launching.quick_play_server | Start the instance and join a selected multiplayer server | `ui/pages/instance/ServersPage.cpp` | `gpui/workspace/editor/content.rs` | Present | Not run |
| launching.validation | Fail launch with an actionable error when required instance files, dependencies or settings are invalid | `LaunchController.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.download_failures | Show each failed launch download with its file, URL and reason, and copy the diagnostics | `net/NetJob.cpp`, `ui/dialogs/NetworkJobFailedDialog.cpp` | `net/NetJob.cpp`, `sheep/LaunchSession.cpp`, `gpui/workspace/view/download_failure.rs` · Sheep shows terminal failures and offers per-file URL and full report copy. Prism offers Retry and copies selected URLs. | Different | Passed 2026-12-15 |
| launching.prepare | Download and prepare Minecraft libraries, assets and metadata before starting the process | `minecraft/MinecraftInstance.cpp` | `sheep/LaunchSession.cpp` | Present | Not run |
| launching.prelaunch_profile_reload | Resolve profile changes from a pre-launch command without repeating the command | `minecraft/MinecraftInstance.cpp`, `launch/steps/LaunchCommand.cpp`, `minecraft/PackProfile.cpp` | `minecraft/MinecraftInstance.cpp`, `minecraft/MinecraftLoadAndCheck.cpp`, `minecraft/PackProfile.cpp` Sheep protects external edits against deferred saves and resolves the changed profile before continuing. | Different | Passed 2026-12-15 |
| launching.prelaunch_profile_invalid | Stop launch if a pre-launch command leaves a malformed component profile | `minecraft/MinecraftInstance.cpp`, `minecraft/PackProfile.cpp` | `minecraft/MinecraftInstance.cpp`, `minecraft/MinecraftLoadAndCheck.cpp`, `minecraft/PackProfile.cpp` Sheep surfaces the failure and preserves the external file for repair. | Different | Passed 2026-12-15 |
| launching.prelaunch_profile_java | Recheck Java compatibility when the pre-launch command changes the component profile | `minecraft/MinecraftInstance.cpp`, `minecraft/launch/VerifyJavaInstall.cpp` | `minecraft/MinecraftInstance.cpp`, `minecraft/launch/VerifyJavaInstall.cpp` Sheep validates the updated Java requirements before continuing. | Different | Passed 2026-12-15 |
| launching.progress | Show progress and status while an instance prepares to launch | `ui/dialogs/ProgressDialog.cpp` | `gpui/workspace/view.rs` | Present | Not run |
| launching.cancel | Cancel a launch from its progress UI | `LaunchController.cpp` | `gpui/workspace/instance_actions.rs` | Present | Not run |
| launching.prevent_duplicate | Prevent a second process for an instance that is already running | `Application.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.running_status | Indicate which instances are running and update the controls when they exit | `ui/MainWindow.cpp` | `gpui/workspace/instance_actions.rs` | Present | Not run |
| launching.show_running | Return to an already running instance from its library entry | — | `gpui/workspace/instance_actions.rs` | Different | Not run |
| launching.stop | Stop a running instance using launcher controls | `Application.cpp` | `gpui/workspace/instance_actions.rs` | Present | Not run |
| launching.stop_confirmation | Ask users to confirm forcibly stopping a running instance | `LaunchController.cpp` | `gpui/workspace/instance_actions.rs`, `gpui/workspace/view.rs`, `gpui/workspace.rs` | Present | Passed 2026-12-15 |
| launching.restart | Restart an instance while its launch is preparing | `ui/InstanceWindow.cpp`, `LaunchController.cpp`, `launch/LaunchTask.cpp`, `launch/steps/LaunchCommand.cpp` | `gpui/workspace/instance_actions.rs`, `gpui/workspace/view.rs`, `gpui/workspace.rs` Sheep offers Restart Launch during preparation without the force-stop confirmation. | Different | Passed 2026-12-15 |
| launching.restart_running | Confirm force stop and restart a running client | `ui/InstanceWindow.cpp`, `LaunchController.cpp` | `gpui/workspace/instance_actions.rs`, `gpui/workspace/view.rs`, `gpui/workspace.rs` | Present | Not run |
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
| launching.console_upload | Upload the live console log to the configured paste service | `ui/pages/instance/LogPage.cpp` | — | Missing | Not run |
| launching.console_limits | Apply line limits and overflow behavior to the live console | `ui/pages/instance/LogPage.cpp` | `gpui/launch/console.rs` | Present | Not run |
| launching.profiler | Pause launch for an attached profiler and let the user proceed | `LaunchController.cpp` | — | Missing | Not run |
| launching.console_font | Change the live console font and font size | `ui/pages/instance/LogPage.cpp` | `gpui/workspace/editor.rs` | Present | Not run |
| launching.close_after_launch | Hide the launcher when the game starts if configured | `ui/widgets/MinecraftSettingsWidget.cpp`, `minecraft/MinecraftInstance.cpp`, `minecraft/launch/LauncherPartLaunch.cpp` | `sheep/LaunchSession.cpp`, `sheep/InstanceSettings.cpp`, `gpui/workspace/editor/settings.rs`, `gpui/workspace/preferences.rs`, `gpui/workspace/view.rs`, `gpui/workspace.rs` Sheep hides launcher controls after the embedded client appears and offers Show Launcher in the same window. | Different | Passed 2026-12-15 |
| launching.quit_after_game | Quit the launcher when the game stops if configured | `Application.cpp` | `gpui/workspace.rs` | Present | Not run |
| launching.offline_name | Choose a player name for an offline launch | `ui/dialogs/ChooseOfflineNameDialog.cpp` | — | Missing | Not run |
| launching.subtask_progress | Show per-task progress while a job runs | `ui/widgets/SubTaskProgressBar.cpp` | `sheep/LaunchSession.cpp` Progress is forwarded as launch events. | Partial | Not run |
