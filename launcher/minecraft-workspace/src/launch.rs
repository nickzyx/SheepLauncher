pub(crate) mod console;

use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct RunningGame {
    pub pid: u32,
    pub result: Option<Result<i32, String>>,
}

impl RunningGame {
    pub fn id(&self) -> u32 {
        self.pid
    }

    pub fn backend_exited(&mut self, code: Option<i32>, error: Option<String>) {
        self.result = Some(match (error, code) {
            (Some(error), _) => Err(error),
            (None, Some(code)) => Ok(code),
            (None, None) => Err("The backend did not report an exit code.".to_owned()),
        });
    }
}

pub(crate) fn prepare_window_agent(directory: &Path) -> Result<PathBuf, String> {
    let agent = directory.join("libminecraft_workspace_window.dylib");
    #[cfg(target_os = "macos")]
    let agent_bytes = include_bytes!(concat!(
        env!("OUT_DIR"),
        "/libminecraft_workspace_window.dylib"
    ));
    #[cfg(not(target_os = "macos"))]
    let agent_bytes: &[u8] = &[];
    fs::write(&agent, agent_bytes)
        .map_err(|error| format!("Couldn’t prepare the macOS game window agent: {error}"))?;
    Ok(agent)
}
