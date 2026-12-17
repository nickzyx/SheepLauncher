#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod backend;
#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod client;
#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod icons;
#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod keybindings;
#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod launch;
#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod macos;
#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
mod workspace;

#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
gpui::actions!(launcher, [Quit, CloseAuxiliaryWindow]);

#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
fn configure_shortcuts(
    bindings: &keybindings::TabKeybindings,
    cx: &mut gpui::App,
) -> Result<(), String> {
    configure_launcher_shortcuts(bindings, cx);
    configure_focus_shortcut(bindings).inspect_err(|_| {
        macos::register_tabs_hotkey(None);
    })
}

#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
fn configure_launcher_shortcuts(bindings: &keybindings::TabKeybindings, cx: &mut gpui::App) {
    use gpui::{Action, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem};
    use keybindings::{PaneAction, TabCommand, WORKSPACE_KEY_CONTEXT};

    let workspace_context = KeyBindingContextPredicate::parse(WORKSPACE_KEY_CONTEXT).unwrap();
    let auxiliary_close_context =
        KeyBindingContextPredicate::parse("AuxiliaryWindow && !TextInput").unwrap();
    let mut keys = vec![KeyBinding::new(
        "cmd-w",
        CloseAuxiliaryWindow,
        Some("AuxiliaryWindow"),
    )];
    let mut tab_items = Vec::new();
    let mut pane_items = Vec::new();
    for command in TabCommand::all() {
        let action: Box<dyn Action> = match command {
            TabCommand::New => Box::new(workspace::NewTab),
            TabCommand::Rename => Box::new(workspace::RenameTab),
            TabCommand::Close => Box::new(workspace::CloseTab),
            TabCommand::Next => Box::new(workspace::NextTab),
            TabCommand::Previous => Box::new(workspace::PreviousTab),
            TabCommand::Palette => Box::new(workspace::OpenCommandPalette),
            TabCommand::Settings => Box::new(workspace::OpenLauncherSettings),
            TabCommand::FocusTabBar => Box::new(workspace::FocusTabBar),
            TabCommand::Quit => Box::new(Quit),
            TabCommand::Pane(action) => Box::new(action),
            TabCommand::Group(action) => Box::new(action),
            TabCommand::Instance(action) => Box::new(action),
        };
        let context = matches!(
            command,
            TabCommand::Rename
                | TabCommand::Pane(_)
                | TabCommand::Group(_)
                | TabCommand::Instance(_)
        )
        .then(|| workspace_context.clone().into());
        for binding in bindings.bindings(command) {
            let keystroke = binding.gpui_binding();
            keys.push(
                KeyBinding::load(
                    &keystroke,
                    action.boxed_clone(),
                    context.clone(),
                    false,
                    None,
                    cx,
                )
                .expect("validated shortcut must round-trip through GPUI"),
            );
            if command == TabCommand::Pane(PaneAction::Close) && keystroke != "cmd-w" {
                keys.push(
                    KeyBinding::load(
                        &keystroke,
                        Box::new(CloseAuxiliaryWindow),
                        Some(auxiliary_close_context.clone().into()),
                        false,
                        None,
                        cx,
                    )
                    .expect("validated shortcut must round-trip through GPUI"),
                );
            }
        }
        if !matches!(
            command,
            TabCommand::Settings
                | TabCommand::Palette
                | TabCommand::Quit
                | TabCommand::Group(_)
                | TabCommand::Instance(_)
        ) {
            if command == TabCommand::FocusTabBar {
                tab_items.push(MenuItem::separator());
            }
            let items = if matches!(command, TabCommand::Pane(_)) {
                &mut pane_items
            } else {
                &mut tab_items
            };
            items.push(MenuItem::Action {
                name: command.label().into(),
                action,
                os_action: None,
                checked: false,
                disabled: false,
            });
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(keys);
    cx.set_menus([
        Menu {
            name: "Minecraft Workspace".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Settings…", workspace::OpenLauncherSettings),
                MenuItem::action("Command Palette…", workspace::OpenCommandPalette),
                MenuItem::separator(),
                MenuItem::action("Quit Minecraft Workspace", Quit),
            ],
        },
        Menu {
            name: "Tab".into(),
            disabled: false,
            items: tab_items,
        },
        Menu {
            name: "Pane".into(),
            disabled: false,
            items: pane_items,
        },
    ]);
}

#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
fn configure_focus_shortcut(bindings: &keybindings::TabKeybindings) -> Result<(), String> {
    let binding = bindings.binding(keybindings::TabCommand::FocusTabBar);
    let row = binding.map(keybindings::TabBinding::native_row);
    if macos::register_tabs_hotkey(row.as_deref()) {
        return Ok(());
    }
    Err(match binding {
        Some(binding) => format!(
            "macOS couldn’t register {} for the global Focus Tab Bar shortcut.",
            binding.display()
        ),
        None => "macOS couldn’t remove the global Focus Tab Bar shortcut.".into(),
    })
}

#[cfg(any(target_os = "macos", all(clippy, workspace_linux_lint)))]
fn main() {
    use gpui::{
        Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size,
    };

    use backend::{Configuration, Invocation, OpenRequest};
    fn fail(error: String) -> ! {
        eprintln!("{error}");
        std::process::exit(1)
    }
    let mut invocation = Invocation::from_args().unwrap_or_else(|e| fail(e));
    let root = client::WorkspaceStore::root_path().unwrap_or_else(|e| fail(e.to_string()));
    let mut config =
        Configuration::detect(&root, invocation.data.as_deref()).unwrap_or_else(|e| fail(e));
    let owner = config
        .claim_frontend(&mut invocation)
        .unwrap_or_else(|e| fail(e));
    if owner.is_none() && !matches!(invocation.request, OpenRequest::Activate) {
        config
            .forward(&invocation.request)
            .unwrap_or_else(|e| fail(e));
        return;
    }

    let (sender, requests) = async_channel::unbounded();
    let application = gpui_platform::application()
        .with_assets(icons::LauncherIcons)
        .with_quit_mode(QuitMode::LastWindowClosed);
    let reopen = sender.clone();
    application.on_reopen(move |_| {
        let _ = reopen.try_send(OpenRequest::Activate);
    });
    application.on_open_urls(move |mut urls| {
        urls.retain(|url| OpenRequest::supports_import_url(url));
        for batch in urls.chunks(32) {
            let _ = sender.try_send(OpenRequest::Import {
                urls: batch.to_vec(),
            });
        }
    });
    application.run(move |cx| {
        let Some(owner) = owner else {
            let mut request = requests.try_recv().unwrap_or(OpenRequest::Activate);
            loop {
                config.forward(&request).unwrap_or_else(|e| fail(e));
                let Ok(next) = requests.try_recv() else { break };
                request = next;
            }
            std::process::exit(0);
        };
        cx.set_reduce_motion(macos::reduce_motion());
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_app_quit(|_| {
            macos::prepare_settings_windows_for_shutdown();
            std::future::ready(())
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(960.0), px(640.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(420.0), px(320.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Minecraft Workspace".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(13.0), px(15.0))),
                }),
                app_owns_titlebar_drag: true,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| workspace::Workspace::new(window, owner, invocation, requests, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(not(any(target_os = "macos", all(clippy, workspace_linux_lint))))]
fn main() {
    eprintln!("Minecraft Workspace currently requires macOS.");
}
