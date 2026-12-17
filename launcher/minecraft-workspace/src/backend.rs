use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::macos::TabTarget;

mod shortcut;
pub use shortcut::{Invocation, OpenRequest, ShortcutLaunch};

type Reply = Result<Value, String>;
type Pending = Arc<Mutex<HashMap<u64, Sender<Reply>>>>;
const MAX_PACKET: u64 = 16 * 1024 * 1024;
const DISCONNECTED: &str = "The Sheep backend disconnected.";

pub struct Configuration {
    data: PathBuf,
    executable: PathBuf,
}

impl Configuration {
    fn backend_executable() -> Result<PathBuf, String> {
        let executable = match env::var_os("SHEEP_BACKEND") {
            Some(path) => PathBuf::from(path),
            None => env::current_exe()
                .map_err(|error| error.to_string())?
                .with_file_name("sheep-backend"),
        };
        if !executable.is_file() {
            return Err(format!(
                "Couldn’t find the Sheep backend at {}. Place sheep-backend beside SheepLauncher or set SHEEP_BACKEND.",
                executable.display()
            ));
        }
        if !executable.is_absolute() {
            return Err("SHEEP_BACKEND must be an absolute path to sheep-backend.".into());
        }
        Ok(executable)
    }

    pub fn detect(root: &Path, override_data: Option<&Path>) -> Result<Self, String> {
        let executable = Self::backend_executable()?;
        let data = override_data
            .map(Path::to_path_buf)
            .or_else(|| env::var_os("SHEEP_DATA_DIR").map(PathBuf::from))
            .unwrap_or_else(|| {
                let previous = root.join("Sheep").join("prism");
                if previous.is_dir() {
                    previous
                } else {
                    root.with_file_name("SheepLauncher")
                }
            });
        if !data.is_absolute()
            || data
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err("SHEEP_DATA_DIR must be an absolute path.".into());
        }
        Ok(Self { executable, data })
    }

    fn prepare_data(&self) -> Result<PathBuf, String> {
        let data = resolved_path(&self.data)?;
        let home = crate::client::WorkspaceStore::root_path().map_err(|error| error.to_string())?;
        let legacy = resolved_path(&home.join("library"))?;
        let home = resolved_path(&home)?;
        let prism = resolved_path(
            &home
                .parent()
                .expect("Application Support directory")
                .join("PrismLauncher"),
        )?;
        let workspace = resolved_path(&home.join("Sheep/workspace"))?;
        if paths_overlap(&data, &legacy)
            || paths_overlap(&data, &prism)
            || paths_overlap(&data, &workspace)
        {
            return Err("SHEEP_DATA_DIR must use a separate Sheep data directory.".into());
        }
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&data)
            .map_err(|error| format!("Couldn’t open Sheep data: {error}"))?;
        Ok(data)
    }

    pub async fn start(self) -> Result<(Backend, Receiver<Event>, u32), String> {
        let private = tempfile::Builder::new()
            .prefix("sheep-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .map_err(|error| format!("Couldn’t create a private backend socket: {error}"))?;
        let data = self.prepare_data()?;
        let socket = private.path().join("rpc");
        let mut child = Command::new(&self.executable)
            .env(
                "SHEEP_FRONTEND_EXECUTABLE",
                env::current_exe().map_err(|e| e.to_string())?,
            )
            .arg("--socket")
            .arg(&socket)
            .arg("--data")
            .arg(&data)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|error| format!("Couldn’t start {}: {error}", self.executable.display()))?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let stream = loop {
            match UnixStream::connect(&socket) {
                Ok(stream) => break stream,
                Err(error) => {
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(format!(
                            "The Sheep backend exited during startup ({status})."
                        ));
                    }
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("Couldn’t connect to the Sheep backend: {error}"));
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        };
        let pid = child.id();
        thread::spawn(move || {
            let _ = child.wait();
            drop(private);
        });
        let (backend, events) = Backend::connect(stream, data)
            .map_err(|error| format!("Couldn’t open the backend connection: {error}"))?;
        let response = backend.request("hello", json!({ "version": 1 })).await?;
        if response.get("version").and_then(Value::as_u64) != Some(1) {
            return Err("The Sheep backend reported an unsupported protocol version.".into());
        }
        Ok((backend, events, pid))
    }
}

fn resolved_path(path: &Path) -> Result<PathBuf, String> {
    let mut missing = Vec::new();
    for ancestor in path.ancestors() {
        match ancestor.canonicalize() {
            Ok(mut resolved) => {
                resolved.extend(missing.iter().rev());
                return Ok(resolved);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if let Some(name) = ancestor.file_name() {
                    missing.push(name);
                } else {
                    return Err(format!("Invalid Sheep data directory: {}", path.display()));
                }
            }
            Err(error) => return Err(format!("Couldn’t resolve {}: {error}", path.display())),
        }
    }
    Err(format!("Couldn’t resolve {}.", path.display()))
}

fn paths_overlap(left: &Path, right: &Path) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

pub struct Backend {
    data: PathBuf,
    stream: UnixStream,
    outgoing: Sender<Value>,
    pending: Pending,
    next_id: AtomicU64,
}

impl Backend {
    pub(crate) fn data_directory(&self) -> &Path {
        &self.data
    }

    fn connect(stream: UnixStream, data: PathBuf) -> io::Result<(Self, Receiver<Event>)> {
        let (outgoing, requests) = async_channel::unbounded::<Value>();
        let (sender, events) = async_channel::unbounded();
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let read_stream = stream.try_clone()?;
        let mut write_stream = stream.try_clone()?;
        thread::spawn(move || {
            while let Ok(request) = requests.recv_blocking() {
                let mut encoded = request.to_string().into_bytes();
                encoded.push(b'\n');
                if write_stream.write_all(&encoded).is_err() {
                    break;
                }
            }
            let _ = write_stream.shutdown(Shutdown::Both);
        });
        let reader_pending = pending.clone();
        let reader_outgoing = outgoing.clone();
        thread::spawn(move || {
            let error = read_messages(read_stream, &reader_pending, &sender)
                .err()
                .unwrap_or_else(|| DISCONNECTED.into());
            reader_outgoing.close();
            for (_, reply) in reader_pending.lock().unwrap().drain() {
                let _ = reply.try_send(Err(error.clone()));
            }
            let _ = sender.try_send(Event::Disconnected(error));
        });
        Ok((
            Self {
                data,
                stream,
                outgoing,
                pending,
                next_id: AtomicU64::new(1),
            },
            events,
        ))
    }

    pub fn disconnect(&self) {
        self.outgoing.close();
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    pub fn cancel(&self, id: &str) {
        self.send_cancel("launch.cancel", json!({ "launchId": id }));
    }

    pub fn cancel_login(&self, id: &str) {
        self.send_cancel("accounts.cancel", json!({ "loginId": id }));
    }

    fn send_cancel(&self, method: &str, params: Value) {
        let _ = self.outgoing.try_send(json!({
            "jsonrpc": "2.0",
            "id": self.next_id.fetch_add(1, Ordering::Relaxed),
            "method": method,
            "params": params,
        }));
    }

    pub async fn request(&self, method: &str, params: Value) -> Reply {
        self.queue_request(method, params)?
            .recv()
            .await
            .unwrap_or_else(|_| Err(DISCONNECTED.into()))
    }

    pub(crate) fn queue_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Receiver<Reply>, String> {
        let (sender, receiver) = async_channel::bounded(1);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.pending.lock().unwrap().insert(id, sender);
        if self
            .outgoing
            .try_send(json!({
                "jsonrpc": "2.0", "id": id, "method": method, "params": params,
            }))
            .is_err()
        {
            self.pending.lock().unwrap().remove(&id);
            return Err(DISCONNECTED.into());
        }
        Ok(receiver)
    }

    pub async fn versions(&self, refresh: bool) -> Result<CreationCatalog, String> {
        serde_json::from_value(
            self.request(
                "versions.list",
                json!({"refresh":refresh, "includeLoaders":true}),
            )
            .await?,
        )
        .map_err(|error| format!("Couldn’t read Minecraft versions from Sheep: {error}"))
    }

    pub async fn java(&self) -> Result<JavaRuntimes, String> {
        serde_json::from_value(self.request("java.list", json!({})).await?)
            .map_err(|error| format!("Couldn’t read Java runtimes from Sheep: {error}"))
    }

    pub async fn accounts(&self, method: &str, params: Value) -> Result<Accounts, String> {
        let accounts: Accounts = serde_json::from_value(self.request(method, params).await?)
            .map_err(|_| "Couldn’t read account information from Sheep.".to_owned())?;
        if !accounts.active_id.is_empty() && accounts.active().is_none() {
            return Err("The selected Minecraft account is unavailable.".into());
        }
        Ok(accounts)
    }

    pub async fn cape(&self, account_id: &str, cape_id: &str) -> Result<Vec<u8>, String> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let reply = self
            .request(
                "accounts.cape",
                json!({
                    "accountId": account_id, "capeId": cape_id
                }),
            )
            .await?;
        reply["png"]
            .as_str()
            .filter(|value| value.len() <= 350_000)
            .and_then(|value| STANDARD.decode(value).ok())
            .filter(|png| png.len() <= 256 * 1024 && png.starts_with(b"\x89PNG\r\n\x1a\n"))
            .ok_or_else(|| "Couldn’t read this cape from Sheep.".to_owned())
    }

    pub async fn instances(&self) -> Result<Library, String> {
        serde_json::from_value::<Library>(self.request("instances.list", json!({})).await?)
            .map_err(|error| format!("Couldn’t read the Sheep instance list: {error}"))
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn read_messages(
    stream: UnixStream,
    pending: &Pending,
    events: &Sender<Event>,
) -> Result<(), String> {
    let mut stream = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        let bytes = (&mut stream)
            .take(MAX_PACKET + 1)
            .read_until(b'\n', &mut line)
            .map_err(|error| format!("Couldn’t read from the Sheep backend: {error}"))?;
        if bytes == 0 {
            return Ok(());
        }
        if bytes as u64 > MAX_PACKET || !line.ends_with(b"\n") {
            return Err("The Sheep backend returned an invalid message length.".into());
        }
        let mut message: Value = serde_json::from_slice(&line)
            .map_err(|error| format!("The Sheep backend returned invalid JSON: {error}"))?;
        if message["jsonrpc"] != "2.0" {
            return Err("The Sheep backend returned an invalid JSON-RPC version.".into());
        }
        if let Some(id) = message["id"].as_u64() {
            if let Some(reply) = pending.lock().unwrap().remove(&id) {
                let response = match message.get_mut("result") {
                    Some(value) => Ok(value.take()),
                    None => Err(message["error"]["message"]
                        .as_str()
                        .unwrap_or("The Sheep backend rejected a request.")
                        .to_owned()),
                };
                let _ = reply.try_send(response);
            }
        } else if message["method"] == "instances.changed" {
            let _ = events.try_send(Event::LibraryChanged);
        } else if message["method"] == "shortcut.open" {
            if let Ok(launch) = serde_json::from_value::<ShortcutLaunch>(message["params"].take())
                && launch.valid()
            {
                let _ = events.try_send(Event::Open(OpenRequest::Shortcut(launch)));
            }
        } else if message["method"] == "launcher.open" {
            if let Ok(request) = serde_json::from_value::<OpenRequest>(message["params"].take())
                && request.valid()
            {
                let _ = events.try_send(Event::Open(request));
            }
        } else if message["method"] == "launch.event" {
            let launch = serde_json::from_value(message["params"].take()).map_err(|error| {
                format!("The Sheep backend returned an invalid launch event: {error}")
            })?;
            let _ = events.try_send(Event::Launch(launch));
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Accounts {
    pub configured: bool,
    pub accounts: Vec<Account>,
    pub active_id: String,
    #[serde(default)]
    pub demo_selected: bool,
    pub login: Option<Login>,
}

impl Accounts {
    pub fn active(&self) -> Option<&Account> {
        self.accounts
            .iter()
            .find(|a| !a.id.is_empty() && a.id == self.active_id)
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub owns_minecraft: bool,
    #[serde(default)]
    pub offline: bool,
    #[serde(default)]
    pub launch_eligible: bool,
    pub status: Option<String>,
    pub skin: Option<String>,
    face_bgra: Option<String>,
    pub skin_variant: Option<String>,
    #[serde(default)]
    pub capes: Vec<Cape>,
    #[serde(skip)]
    face_cache: Arc<std::sync::OnceLock<Option<Arc<gpui::RenderImage>>>>,
}

#[derive(Clone, Deserialize)]
pub struct Cape {
    pub id: String,
    pub name: String,
    pub active: bool,
}

impl Account {
    pub fn reuse_face(&mut self, previous: &Self) {
        if self.face_bgra == previous.face_bgra {
            self.face_cache = previous.face_cache.clone();
        }
    }

    pub fn skin_png(&self) -> Option<Vec<u8>> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use image::ImageDecoder;
        let encoded = self.skin.as_deref().filter(|s| s.len() <= 350_000)?;
        let data = STANDARD.decode(encoded).ok()?;
        let decoder = image::codecs::png::PngDecoder::new(io::Cursor::new(&data)).ok()?;
        let (64, 32 | 64) = decoder.dimensions() else {
            return None;
        };
        Some(data)
    }

    pub fn face(&self) -> Option<Arc<gpui::RenderImage>> {
        self.face_cache
            .get_or_init(|| {
                use base64::{Engine, engine::general_purpose::STANDARD};
                use image::{Frame, RgbaImage, imageops};
                let mut pixels = vec![0; 8 * 8 * 4];
                if STANDARD
                    .decode_slice(self.face_bgra.as_ref()?, &mut pixels)
                    .ok()?
                    != pixels.len()
                {
                    return None;
                }
                let face = RgbaImage::from_raw(8, 8, pixels)?;
                let face = imageops::resize(&face, 32, 32, imageops::FilterType::Nearest);
                Some(Arc::new(gpui::RenderImage::new([Frame::new(face)])))
            })
            .clone()
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Login {
    pub id: String,
    pub state: String,
    pub status: String,
    pub url: Option<String>,
    pub browser_url: Option<String>,
    pub user_code: Option<String>,
    pub expires_in: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreationCatalog {
    pub versions: Vec<Release>,
    pub loaders: Vec<Loader>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Loader {
    pub uid: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    #[serde(rename = "id")]
    pub version: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "releaseTime", default)]
    pub release_time: String,
    #[serde(default)]
    pub recommended: bool,
}

impl Release {
    pub(crate) fn matches_filter(&self, query: &str) -> bool {
        query.split_whitespace().all(|term| {
            self.version.to_lowercase().contains(term)
                || self.kind.to_lowercase().contains(term)
                || (self.recommended && "recommended".starts_with(term))
        })
    }
}

#[derive(Deserialize)]
pub struct CustomIcon {
    pub key: String,
    pub path: PathBuf,
}

#[derive(Deserialize)]
pub struct Library {
    #[serde(default, rename = "canUndoTrash")]
    pub can_undo_trash: bool,
    pub instances: Vec<InstanceRecord>,
    #[serde(rename = "globalPlaytime")]
    pub global_playtime: Option<String>,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(rename = "modsDirectory")]
    pub mods_directory: Option<PathBuf>,
    #[serde(rename = "skinsDirectory")]
    pub skins_directory: Option<PathBuf>,
    #[serde(default, rename = "refreshAfterLaunch")]
    pub refresh_after_launch: bool,
    #[serde(default, rename = "customIcons")]
    pub custom_icons: Vec<CustomIcon>,
    #[serde(default, rename = "showModIssues")]
    pub show_mod_issues: bool,
}

#[derive(Deserialize)]
pub struct JavaRuntimes {
    pub paths: Vec<String>,
    pub selected: String,
    pub pinnable: Vec<u32>,
    #[serde(rename = "metadataLoaded")]
    pub metadata_loaded: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JavaInstallation {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) removable: bool,
    pub(crate) path: String,
    pub(crate) version: String,
    pub(crate) major: u32,
    pub(crate) architecture: String,
    #[serde(rename = "is64Bit")]
    pub(crate) is_64_bit: bool,
}

#[derive(Deserialize)]
pub(crate) struct JavaInstallations {
    pub(crate) installations: Vec<JavaInstallation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecord {
    #[serde(default)]
    pub uuid: String,
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub game_root: PathBuf,
    pub instance_account_id: Option<String>,
    pub window_size: Option<[u32; 2]>,
    #[serde(default)]
    pub launch_maximized: bool,
    pub group: Option<String>,
    #[serde(default)]
    pub last_launch: u64,
    #[serde(rename = "maxMiB")]
    pub max_mib: Option<u64>,
    #[serde(rename = "minMiB")]
    pub min_mib: Option<u64>,
    #[serde(default)]
    pub playtime_seconds: u64,
    pub playtime_label: String,
    pub show_game_time: Option<bool>,
    #[cfg(test)]
    pub count_game_time: Option<bool>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub override_console: bool,
    #[serde(default)]
    pub show_console: bool,
    #[serde(default)]
    pub show_console_on_error: bool,
    #[serde(default)]
    pub auto_close_console: bool,
    pub version: Option<String>,
    pub icon: Option<String>,
    #[cfg(test)]
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub can_link: bool,
    #[serde(default)]
    pub can_hard_link: bool,
    #[serde(default)]
    pub can_clone: bool,
    #[serde(default)]
    pub file_system: String,
}

pub enum Event {
    LibraryChanged,
    Open(OpenRequest),
    Launch(LaunchEvent),
    Disconnected(String),
}

#[derive(Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum AccountRecovery {
    SignIn,
    Reauthenticate {
        #[serde(rename = "accountId")]
        account_id: String,
    },
}

#[derive(Deserialize)]
pub struct LaunchEvent {
    #[serde(rename = "launchId")]
    pub id: String,
    #[serde(flatten)]
    pub state: LaunchState,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    Launcher,
    Trace,
    Debug,
    Info,
    Message,
    #[serde(alias = "WARN")]
    Warning,
    #[serde(alias = "CRITICAL")]
    Error,
    Fatal,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
pub struct DownloadFailure {
    pub file: String,
    pub url: String,
    pub reason: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LaunchState {
    Progress(LaunchProgress),
    Log {
        message: String,
        #[serde(default)]
        level: LogLevel,
    },
    Started {
        pid: u32,
        #[serde(default, rename = "hideLauncher")]
        hide_launcher: bool,
        #[serde(default, rename = "quitAfterGameStop")]
        quit_after_game_stop: bool,
    },
    ProfilerWait {
        #[serde(rename = "promptId")]
        prompt_id: String,
        name: String,
        message: String,
    },
    Prompt {
        #[serde(rename = "promptId")]
        prompt_id: String,
        title: Option<String>,
        message: String,
        choices: Vec<String>,
    },
    Exited {
        #[serde(rename = "exitCode")]
        exit_code: Option<i32>,
        #[serde(rename = "accountRecovery")]
        account_recovery: Option<AccountRecovery>,
        error: Option<String>,
        #[serde(default, rename = "downloadFailures")]
        download_failures: Vec<DownloadFailure>,
    },
}

#[derive(Deserialize, PartialEq, Eq)]
pub struct LaunchProgress {
    #[serde(flatten)]
    pub status: ProgressStatus,
    #[serde(default)]
    pub subtasks: Vec<LaunchSubtask>,
}

#[derive(Deserialize, PartialEq, Eq)]
pub struct LaunchSubtask {
    pub id: String,
    #[serde(flatten)]
    pub status: ProgressStatus,
}

#[derive(Deserialize, PartialEq, Eq)]
pub struct ProgressStatus {
    pub message: String,
    #[serde(default)]
    pub details: String,
    pub current: Option<i64>,
    pub total: Option<i64>,
}

impl ProgressStatus {
    pub fn range(&self) -> Option<(i64, i64)> {
        let (current, total) = (self.current?, self.total?);
        (current >= 0 && total > 0).then_some((current.min(total), total))
    }
}

pub fn launch_parameters(
    launch_id: &str,
    instance_id: &str,
    tab: &TabTarget,
    agent: &Path,
) -> Value {
    let mut params = json!({
        "launchId": launch_id,
        "instanceId": instance_id,
        "agentPath": agent,
        "frontendPid": std::process::id(),
        "windowId": tab.window_id,
        "topInset": tab.top_inset,
        "width": tab.width,
        "height": tab.height,
        "env": { "MINECRAFT_WORKSPACE_TAB_SELECTION": tab.selection_path },
    });
    if let Some(path) = env::var_os("SHEEP_JAVA_PATH") {
        params["javaPath"] = json!(PathBuf::from(path));
    }
    params
}

#[cfg(test)]
mod cross_process;

#[cfg(test)]
mod launch_progress_tests {
    use super::*;

    #[test]
    fn progress_snapshots_preserve_counts_and_active_downloads() {
        let event: LaunchEvent = serde_json::from_value(json!({
            "type": "progress", "launchId": "test", "message": "Downloading libraries",
            "current": 1, "total": 4, "subtasks": [
                {"id": "large", "message": "Downloading client.jar", "details": "3 GiB",
                 "current": 3_221_225_472_u64, "total": 4_294_967_296_u64},
                {"id": "unknown", "message": "Downloading assets.json",
                 "current": 0, "total": -1},
            ]
        }))
        .unwrap();
        let LaunchState::Progress(progress) = event.state else {
            panic!("Expected a progress event");
        };
        assert_eq!(progress.status.range(), Some((1, 4)));
        assert_eq!(progress.subtasks.len(), 2);
        assert_eq!(progress.subtasks[0].id, "large");
        assert_eq!(
            progress.subtasks[0].status.range(),
            Some((3_221_225_472, 4_294_967_296))
        );
        assert_eq!(progress.subtasks[1].status.range(), None);
    }

    #[test]
    fn status_only_event_has_no_downloads_or_numeric_range() {
        let event: LaunchEvent = serde_json::from_value(json!({
            "type": "progress", "launchId": "test", "message": "Preparing Minecraft"
        }))
        .unwrap();
        let LaunchState::Progress(progress) = event.state else {
            panic!("Expected a progress event");
        };
        assert_eq!(progress.status.range(), None);
        assert!(progress.subtasks.is_empty());
    }
}
