use std::{ffi::CString, io};

use async_channel::Receiver;
use block2::{Block, RcBlock};

use crate::keybindings::{GroupAction, InstanceAction, PaneAction, TabCommand};

unsafe extern "C" {
    fn mw_listen_for_shortcut(
        name: *const libc::c_char,
        token: *mut i32,
        handler: &Block<dyn Fn(i32)>,
    ) -> u32;
    fn notify_cancel(token: i32) -> u32;
}

#[derive(Clone, Copy)]
pub enum GameShortcut {
    Settings,
    Palette,
    NewTab,
    RenameTab,
    CloseTab,
    NextTab,
    PreviousTab,
    FocusTabBar,
    Pane(PaneAction),
    Group(GroupAction),
    Instance(InstanceAction),
}

pub struct GameShortcuts {
    events: Receiver<GameShortcut>,
    tokens: Vec<i32>,
}

impl GameShortcuts {
    pub fn listen() -> io::Result<Self> {
        let (sender, events) = async_channel::unbounded();
        let mut listener = Self {
            events,
            tokens: Vec::new(),
        };
        let shortcuts = TabCommand::all().filter_map(|command| {
            let shortcut = match command {
                TabCommand::Settings => GameShortcut::Settings,
                TabCommand::Palette => GameShortcut::Palette,
                TabCommand::New => GameShortcut::NewTab,
                TabCommand::Rename => GameShortcut::RenameTab,
                TabCommand::Close => GameShortcut::CloseTab,
                TabCommand::Next => GameShortcut::NextTab,
                TabCommand::Previous => GameShortcut::PreviousTab,
                TabCommand::Pane(action) => GameShortcut::Pane(action),
                TabCommand::Group(action) => GameShortcut::Group(action),
                TabCommand::Instance(action) => GameShortcut::Instance(action),
                TabCommand::FocusTabBar | TabCommand::Quit => return None,
            };
            Some((command.game_shortcut_name().unwrap(), shortcut))
        });
        for (suffix, shortcut) in shortcuts.chain([("focus-tab-bar", GameShortcut::FocusTabBar)]) {
            let name = CString::new(format!(
                "com.minecraft-workspace.{suffix}.{}",
                std::process::id()
            ))?;
            let sender = sender.clone();
            let handler = RcBlock::new(move |_: i32| {
                let _ = sender.try_send(shortcut);
            });
            let mut token = -1;
            // libnotify copies the block, keeping its sender alive until cancellation.
            let status = unsafe { mw_listen_for_shortcut(name.as_ptr(), &mut token, &handler) };
            if status != 0 {
                return Err(io::Error::other(format!(
                    "notification registration failed ({status})"
                )));
            }
            listener.tokens.push(token);
        }
        Ok(listener)
    }

    pub async fn receive(&self) -> Option<GameShortcut> {
        self.events.recv().await.ok()
    }
}

impl Drop for GameShortcuts {
    fn drop(&mut self) {
        for &token in &self.tokens {
            unsafe { notify_cancel(token) };
        }
    }
}
