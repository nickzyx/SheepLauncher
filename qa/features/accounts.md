# Accounts and skins

| ID | Behavior | Prism | Sheep | Implementation | Verification |
| --- | --- | --- | --- | --- | --- |
| accounts.open_manager | Open the account manager from the launcher | `ui/MainWindow.cpp` | `gpui/workspace/account_window.rs` | Present | Not run |
| accounts.saved_session | Load previously saved Microsoft sessions and restore the default account | `minecraft/auth/AccountList.cpp` | `sheep/Accounts.cpp` | Present | Passed 2026-12-14 |
| accounts.microsoft_sign_in | Start Microsoft device-code sign-in and enroll the resulting Minecraft profile | `ui/dialogs/MSALoginDialog.cpp` | `gpui/workspace/account_window/login.rs` | Present | Not run |
| accounts.open_login_page | Open the Microsoft verification page from the sign-in UI | `ui/dialogs/MSALoginDialog.cpp` | `gpui/workspace/account_window/login.rs` | Present | Not run |
| accounts.copy_device_code | Copy the device code from the sign-in UI | `ui/dialogs/MSALoginDialog.cpp` | `gpui/workspace/account_window/login.rs` | Present | Not run |
| accounts.scan_login_qr | Display a QR code for Microsoft verification | `ui/dialogs/MSALoginDialog.cpp` | `gpui/workspace/account_window/login.rs` | Present | Not run |
| accounts.cancel_sign_in | Cancel a pending Microsoft sign-in | `ui/dialogs/MSALoginDialog.cpp` | `gpui/workspace/account_window/session.rs` | Present | Not run |
| accounts.restart_sign_in | Retry a failed or expired device challenge without closing the account manager | — | `gpui/workspace/account_window/session.rs` | Different | Not run |
| accounts.profile_setup | Set a Minecraft Java profile name when the Microsoft account owns Minecraft but lacks a profile | `ui/dialogs/ProfileSetupDialog.cpp` | — | Missing | Not run |
| accounts.list_profiles | Display saved Microsoft profiles and account statuses | `ui/pages/global/AccountListPage.cpp` | `gpui/workspace/account_window/view.rs` | Present | Not run |
| accounts.account_avatar | Display a profile-head avatar in the launcher account control | `ui/MainWindow.cpp`, `minecraft/auth/MinecraftAccount.cpp` | `gpui/workspace/view/account_manager.rs`, `gpui/backend.rs`, `sheep/Accounts.cpp` | Present | Passed 2026-12-13 |
| accounts.default_account | Set a saved profile as the default account | `ui/pages/global/AccountListPage.cpp` | `gpui/workspace/account_window/view.rs` | Present | Not run |
| accounts.quick_switch | Switch default accounts from the main-window account menu | `ui/MainWindow.cpp` | `gpui/workspace/view/account_manager.rs` | Present | Not run |
| accounts.clear_default | Clear the default, cancel the picker and check pin precedence (Sheep only) | `ui/pages/global/AccountListPage.cpp` | `gpui/workspace/account_window/view.rs`, `gpui/workspace/view/account_manager.rs`, `sheep/Accounts.cpp` | Present | Passed 2026-12-13 |
| accounts.move_account_up | Move a saved account up in the account list | `ui/pages/global/AccountListPage.cpp`, `minecraft/auth/AccountList.cpp` | `gpui/workspace/account_window/view.rs`, `gpui/workspace/account_window/session.rs`, `sheep/Accounts.cpp` · Sheep uses drag-and-drop and focused row shortcuts. | Present | Passed 2026-12-13 |
| accounts.move_account_down | Move a saved account down in the account list | `ui/pages/global/AccountListPage.cpp`, `minecraft/auth/AccountList.cpp` | `gpui/workspace/account_window/view.rs`, `gpui/workspace/account_window/session.rs`, `sheep/Accounts.cpp` · Sheep uses drag-and-drop and focused row shortcuts. | Present | Passed 2026-12-13 |
| accounts.refresh | Refresh a selected account and update its status | `ui/pages/global/AccountListPage.cpp` | `gpui/workspace/account_window/session.rs` | Present | Not run |
| accounts.remove | Confirm removal of a saved Microsoft account | `ui/pages/global/AccountListPage.cpp` | `gpui/workspace/account_window/view.rs` | Present | Not run |
| accounts.offline_profile | Create a named offline profile after adding an eligible Minecraft account | `ui/pages/global/AccountListPage.cpp` | — | Missing | Not run |
| accounts.instance_profile | Pin a saved profile, reopen settings and restore inheritance | `ui/widgets/MinecraftSettingsWidget.cpp`, `LaunchController.cpp` | `gpui/workspace/editor/settings.rs`, `sheep/InstanceSettings.cpp` | Present | Passed 2026-12-13 |
| accounts.instance_profile_missing | Recover from a missing profile without changing the default | `LaunchController.cpp` falls back to the default | `sheep/LaunchSession.cpp`, `gpui/workspace/editor/settings.rs` block launch until a valid choice is made | Different | Passed 2026-12-13 |
| accounts.instance_profile_launch | Launch a pinned instance with the saved player after restart | `LaunchController.cpp` | `sheep/LaunchSession.cpp`, `LaunchController.cpp` | Present | Passed 2026-12-13 |
| accounts.instance_profile_precedence | Explicit shortcut profile overrides the instance pin | `LaunchController.cpp` | `sheep/LaunchSession.cpp`, `gpui/workspace/shortcut.rs` | Present | Passed 2026-12-13 |
| accounts.choose_once | Choose once and retain Ask at launch (Sheep only) | `ui/dialogs/ProfileSelectDialog.cpp` | `gpui/workspace/launch_account.rs`, `gpui/workspace/view/launch_account.rs`, `sheep/LaunchSession.cpp` | Present | Passed 2026-12-13 |
| accounts.pick_at_launch | Remember the original default at launch (Sheep only) | `ui/dialogs/ProfileSelectDialog.cpp` | `gpui/workspace/launch_account.rs`, `gpui/workspace/view/launch_account.rs`, `sheep/LaunchSession.cpp` | Present | Passed 2026-12-13 |
| accounts.appearance_open | Open appearance management for a selected Minecraft profile | `ui/dialogs/skins/SkinManageDialog.cpp` | `gpui/workspace/account_window/wardrobe.rs` | Present | Not run |
| accounts.skin_preview | View and rotate a 3D skin preview | `ui/dialogs/skins/SkinManageDialog.cpp` | `gpui/workspace/account_window/wardrobe.rs` | Present | Not run |
| accounts.skin_model | Switch between classic and slim skin models in preview | `ui/dialogs/skins/SkinManageDialog.cpp` | `gpui/workspace/account_window/wardrobe.rs` | Present | Not run |
| accounts.skin_library | Browse locally saved skins and preview a selection | `ui/dialogs/skins/SkinManageDialog.cpp` | `gpui/workspace/account_window/wardrobe.rs` | Present | Not run |
| accounts.skin_folder | Open the local skins directory | `ui/dialogs/skins/SkinManageDialog.cpp` | `gpui/workspace/account_window/wardrobe.rs` | Present | Not run |
| accounts.skin_import_file | Import a PNG skin from local storage | `ui/dialogs/skins/SkinManageDialog.cpp` | `sheep/SkinLibrary.cpp` | Present | Not run |
| accounts.skin_import_url | Import a skin image from a URL | `ui/dialogs/skins/SkinManageDialog.cpp` | — | Missing | Not run |
| accounts.skin_import_player | Find and import the skin of a Minecraft player by username | `ui/dialogs/skins/SkinManageDialog.cpp` | — | Missing | Not run |
| accounts.skin_rename | Rename a saved local skin | `ui/dialogs/skins/SkinManageDialog.cpp` | — | Missing | Not run |
| accounts.skin_delete | Confirm deletion of a saved local skin | `ui/dialogs/skins/SkinManageDialog.cpp` | — | Missing | Not run |
| accounts.skin_apply | Upload and apply the selected skin to the Microsoft profile | `ui/dialogs/skins/SkinManageDialog.cpp` | — | Missing | Not run |
| accounts.skin_reset | Reset a profile skin to the default | `ui/dialogs/skins/SkinManageDialog.cpp` | — | Missing | Not run |
| accounts.skin_export | Save the selected skin preview as a PNG | — | `gpui/workspace/account_window/wardrobe.rs` | Different | Not run |
| accounts.cape_select | Choose and equip a cape owned by the selected profile | `ui/dialogs/skins/SkinManageDialog.cpp` | `sheep/Accounts.cpp` | Present | Not run |
| accounts.cape_remove | Select No Cape and remove the active cape from the profile | `ui/dialogs/skins/SkinManageDialog.cpp` | `sheep/Accounts.cpp` | Present | Not run |
| accounts.cape_preview | Preview a selected owned cape on the player model | `ui/dialogs/skins/SkinManageDialog.cpp` | `gpui/workspace/account_window/wardrobe.rs` | Present | Not run |
| accounts.copy_login_link | Copy the Microsoft verification link through a dedicated button | — | `gpui/workspace/account_window/login.rs` | Different | Not run |
| accounts.browser_sign_in | Enroll a Microsoft profile through the browser authorization flow | `ui/dialogs/MSALoginDialog.cpp` | — | Missing | Not run |
| accounts.reauthenticate | Start a fresh sign-in for an expired saved profile | `LaunchController.cpp` | `gpui/workspace/account_window/view.rs` | Present | Not run |
