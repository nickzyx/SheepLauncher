use super::Configuration;
use serde::{Deserialize, Serialize};
use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
};

/// Only public identifiers and a Quick Play destination travel between processes.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShortcutLaunch {
    pub uuid: String,
    pub profile: Option<String>,
    pub world: Option<String>,
    pub server: Option<String>,
}

impl ShortcutLaunch {
    pub(super) fn valid(&self) -> bool {
        let id = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
        let target =
            |s: &str| !s.trim().is_empty() && s.len() <= 2048 && !s.chars().any(char::is_control);
        id(&self.uuid)
            && self.profile.as_deref().is_none_or(id)
            && self.server.as_deref().is_none_or(target)
            && self.world.as_deref().is_none_or(|w| {
                self.server.is_none()
                    && target(w)
                    && !matches!(w, "." | "..")
                    && !w.contains(['/', '\\'])
            })
    }
}

pub struct Shortcut {
    pub data: PathBuf,
    pub launch: ShortcutLaunch,
}

impl Shortcut {
    pub fn from_args() -> Result<Option<Self>, String> {
        let mut args = env::args_os().skip(1).peekable();
        if args
            .peek()
            .is_some_and(|arg| arg.to_string_lossy().starts_with("-psn_"))
        {
            args.next();
        }
        if !env::args_os().skip(1).any(|arg| arg == "--launch") {
            return Ok(None);
        }
        let invalid =
            "This Sheep Launcher shortcut is invalid. Create a new shortcut for the instance.";
        let (mut uuid, mut profile, mut world, mut server, mut data) =
            (None, None, None, None, None);
        while let Some(flag) = args.next() {
            let value = args.next().ok_or(invalid)?;
            let field = match flag.to_str() {
                Some("--launch") => &mut uuid,
                Some("--profile") => &mut profile,
                Some("--world") => &mut world,
                Some("--server") => &mut server,
                Some("--data") if data.is_none() => {
                    data = Some(PathBuf::from(value));
                    continue;
                }
                _ => return Err(invalid.into()),
            };
            if field
                .replace(value.into_string().map_err(|_| invalid)?)
                .is_some()
            {
                return Err(invalid.into());
            }
        }
        let launch = ShortcutLaunch {
            uuid: uuid.ok_or(invalid)?,
            profile,
            world,
            server,
        };
        let data = data.ok_or(invalid)?;
        if !data.is_absolute() || !data.is_dir() || !launch.valid() {
            return Err(invalid.into());
        }
        Ok(Some(Self { data, launch }))
    }

    pub fn forward(&self) -> Result<bool, String> {
        if !self.data.join(".sheep.lock").exists() {
            return Ok(false);
        }
        let request = serde_json::to_string(&self.launch).map_err(|e| e.to_string())?;
        let status = Command::new(Configuration::backend_executable()?)
            .arg("--forward-shortcut")
            .arg(&self.data)
            .arg("--request")
            .arg(request)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|e| format!("Couldn’t contact the running launcher: {e}"))?;
        // An unclean exit can leave a stale lock. Let Prism check it on normal startup.
        Ok(status.success())
    }
}
