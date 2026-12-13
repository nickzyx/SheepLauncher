//! Prism owns global game settings. Only presentation preferences and the small
//! subset used to draw the library before the backend connects live in GPUI.
use super::{Edits, Preferences, launcher, services};
use crate::backend::Backend;
use gpui::{AnyWindowHandle, Context, Window};
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(super) struct GlobalState {
    loading: u64,
    saving: bool,
    close_after_save: Option<AnyWindowHandle>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    values: BTreeMap<String, String>,
    java_downloader: bool,
    #[serde(rename = "systemMemoryMiB")]
    system_memory_mib: u64,
}

pub(super) fn local_only(key: &str) -> bool {
    matches!(
        key,
        "AccentSource"
            | "AccentColor"
            | "Theme"
            | "LightTheme"
            | "DarkTheme"
            | "LightExtendedPalette"
            | "DarkExtendedPalette"
            | "ColorScheme"
            | "InterfaceStyle"
            | "TintWithTheme"
            | "IconTheme"
            | "Language"
            | "TheCat"
            | "BackgroundCat"
            | "CatOpacity"
            | "CatFit"
            | "ConsoleFont"
            | "ConsoleFontSize"
    )
}

fn mirror(key: &str) -> bool {
    matches!(
        key,
        "ShowConsole"
            | "AutoCloseConsole"
            | "ShowConsoleOnError"
            | "ConsoleMaxLines"
            | "ConsoleOverflowStop"
            | "ShowGlobalGameTime"
            | "ShowGameTimeWithoutDays"
            | "InstSortMode"
            | "EditInstanceOnDoubleClick"
            | "InstRenamingMode"
            | "IconsDir"
    )
}

// Older Sheep builds stored these six controls only in the GPUI workspace.
fn legacy_edits(config: &str, values: &Edits) -> Edits {
    if crate::client::setting(config, "PrismSettingsMigrated").is_some() {
        return Edits::new();
    }
    [
        "InstSortMode",
        "ShowConsole",
        "AutoCloseConsole",
        "ShowConsoleOnError",
        "ConsoleMaxLines",
        "ConsoleOverflowStop",
    ]
    .into_iter()
    .filter_map(|key| {
        let local = crate::client::setting(config, key)?;
        let valid = match key {
            "InstSortMode" => matches!(local.as_str(), "Name" | "LastLaunch" | "Playtime"),
            "ConsoleMaxLines" => local
                .parse::<u32>()
                .is_ok_and(|v| (10000..=1000000).contains(&v)),
            _ => matches!(local.as_str(), "true" | "false"),
        };
        (valid && values.get(key)? != &local).then_some((key, local))
    })
    .collect()
}

impl Preferences {
    pub(super) fn load_global_settings(&mut self, cx: &mut Context<Self>) {
        self.global.loading += 1;
        let generation = self.global.loading;
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        cx.spawn(async move |weak, cx| {
            let result = backend.request("settings.get", json!({})).await;
            let _ = weak.update(cx, |this, cx| {
                if this.global.loading != generation {
                    return;
                }
                if let Err(error) = this.receive_settings(&backend, result, &Edits::new(), cx) {
                    this.notice = Some(error);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn receive_settings(
        &mut self,
        backend: &Backend,
        result: Result<serde_json::Value, String>,
        sent: &Edits,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let snapshot: Snapshot = serde_json::from_value(result?)
            .map_err(|_| "Invalid launcher settings reply.".to_string())?;
        self.java_downloader = snapshot.java_downloader;
        self.system_memory_mib = snapshot.system_memory_mib;
        if sent.contains_key("JavaDir") {
            self.runtime.reset_backend();
            self.java_runtimes = None;
        }
        self.load_managed_java_if_needed(cx);
        let mut values: Edits = self
            .initial
            .keys()
            .filter_map(|&k| snapshot.values.get(k).map(|v| (k, v.clone())))
            .collect();
        launcher::normalize_preferences(&mut values);
        let config = self
            .launcher
            .read_preferences()
            .map_err(|e| e.to_string())?;
        if sent.is_empty() {
            let mut legacy = legacy_edits(&config, &values);
            legacy.retain(|key, _| self.values[key] == self.initial[key]);
            if !legacy.is_empty() {
                return self.save_global_settings(legacy, cx);
            }
        }
        let mut cached = Edits::new();
        cached.insert("PrismSettingsMigrated", "true".into());
        for (key, value) in values {
            // Keep the masked draft editable across pauses in typing. The
            // backend only returns a placeholder, never the saved secret.
            if value == "••••••••"
                && matches!(key, "ProxyPass" | "FlameKeyOverride" | "ModrinthToken")
            {
                if let Some(draft) = sent.get(key) {
                    self.initial.insert(key, draft.clone());
                    continue;
                }
                if !self.initial[key].is_empty() {
                    continue;
                }
            }
            let edited = self.values[key] != self.initial[key];
            // A save can finish after the next keystroke. Acknowledge only the
            // revision sent, then let autosave flush any newer draft.
            let replace = sent.get(key).map_or(!edited, |v| v == &self.values[key]);
            if replace && self.values[key] != value {
                self.update_value(key, &value, cx);
                if key == "WorldTools" {
                    self.world_tools = services::WorldTools::new(&value, cx);
                }
            }
            if mirror(key) {
                let local = if key == "IconsDir" && value != "icons" {
                    backend
                        .data_directory()
                        .join(&value)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    value.clone()
                };
                cached.insert(key, local);
            }
            self.initial.insert(key, value);
        }
        cached.retain(|key, value| crate::client::setting(&config, key).as_ref() != Some(value));
        crate::client::save_global_preferences(&self.launcher, &cached)
            .map_err(|e| e.to_string())?;
        if !cached.is_empty() || !sent.is_empty() {
            let _ = self.owner.update(cx, |owner, cx| {
                owner.load_library(cx);
                cx.notify();
            });
        }
        Ok(())
    }

    pub(super) fn save_global_settings(
        &mut self,
        changes: Edits,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if changes.is_empty() || self.global.saving {
            return Ok(());
        }
        if (changes.contains_key("InstanceDir") || changes.contains_key("AdditionalInstanceDirs"))
            && self
                .owner
                .upgrade()
                .is_some_and(|owner| owner.read(cx).has_open_editors(cx))
        {
            return Err("Close the instance editor before switching instance folders.".into());
        }
        let backend = self
            .sheep
            .clone()
            .ok_or("Connect to the Prism backend to save these settings.")?;
        let response = backend.queue_request("settings.update", json!({"changes":changes}))?;
        self.global.saving = true;
        self.global.loading += 1;
        cx.spawn(async move |weak, cx| {
            let result = response
                .recv()
                .await
                .unwrap_or_else(|_| Err("Disconnected while saving settings.".into()));
            let _ = weak.update(cx, |this, cx| {
                this.global.saving = false;
                let result = if this
                    .sheep
                    .as_ref()
                    .is_some_and(|b| Arc::ptr_eq(b, &backend))
                {
                    this.receive_settings(&backend, result, &changes, cx)
                } else {
                    Err("The backend changed. Retry saving the settings.".into())
                };
                if let Err(error) = result {
                    this.save_error = Some(error);
                    if let Some(handle) = this.global.close_after_save.take() {
                        let prefs = cx.weak_entity();
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, window, cx| {
                                let _ =
                                    prefs.update(cx, |prefs, cx| prefs.confirm_discard(window, cx));
                            });
                        });
                    }
                } else {
                    if this.pending_save.is_none() {
                        this.autosave(cx);
                    }
                    if !this.global.saving
                        && let Some(handle) = this.global.close_after_save.take()
                    {
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, window, cx| {
                                window.dispatch_action(Box::new(crate::CloseAuxiliaryWindow), cx)
                            });
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    pub(super) fn wait_for_settings(&mut self, window: &Window, _cx: &mut Context<Self>) -> bool {
        if self.global.saving {
            self.global.close_after_save = Some(window.window_handle());
        }
        self.global.saving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_only_imports_legacy_controls_once() {
        let defaults = Edits::from([
            ("InstSortMode", "Name".into()),
            ("ConsoleMaxLines", "100000".into()),
            ("ShowConsole", "false".into()),
        ]);
        let config =
            "InstSortMode=LastLaunch\nConsoleMaxLines=bad\nShowConsole=true\nProxyPass=test\n";
        assert_eq!(
            legacy_edits(config, &defaults),
            Edits::from([
                ("InstSortMode", "LastLaunch".into()),
                ("ShowConsole", "true".into())
            ])
        );
        assert!(
            legacy_edits(&format!("{config}PrismSettingsMigrated=true\n"), &defaults).is_empty()
        );
    }

    #[test]
    fn credentials_and_environment_stay_out_of_workspace_preferences() {
        for key in [
            "ProxyPass",
            "ProxyUser",
            "FlameKeyOverride",
            "ModrinthToken",
            "Env",
        ] {
            assert!(!local_only(key) && !mirror(key));
        }
    }
}
