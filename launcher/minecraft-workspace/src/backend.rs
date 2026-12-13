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

type Reply = Result<Value, String>;
type Pending = Arc<Mutex<HashMap<u64, Sender<Reply>>>>;
const MAX_PACKET: u64 = 16 * 1024 * 1024;
const DISCONNECTED: &str = "The Sheep backend disconnected.";

pub struct Configuration {
    data: PathBuf,
    executable: PathBuf,
}

impl Configuration {
    pub fn detect(root: &Path) -> Result<Self, String> {
        let executable = env::var_os("SHEEP_BACKEND");
        let data = env::var_os("SHEEP_DATA_DIR");
        let executable = match executable {
            Some(path) => PathBuf::from(path),
            None => env::current_exe()
                .map_err(|error| error.to_string())?
                .with_file_name("sheep-backend"),
        };
        if !executable.is_file() {
            return Err(format!(
                "Couldn’t find the Prism backend at {}. Place sheep-backend beside SheepLauncher or set SHEEP_BACKEND.",
                executable.display()
            ));
        }
        let data = data
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("Sheep").join("prism"));
        if !executable.is_absolute() {
            return Err("SHEEP_BACKEND must be an absolute path to sheep-backend.".into());
        }
        if !data.is_absolute()
            || data
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err("SHEEP_DATA_DIR must be an absolute path.".into());
        }
        Ok(Self { executable, data })
    }

    pub async fn start(self) -> Result<(Backend, Receiver<Event>, u32), String> {
        // Use /tmp directly because macOS limits UNIX socket paths to 103 bytes.
        let private = tempfile::Builder::new()
            .prefix("sheep-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .map_err(|error| format!("Couldn’t create a private backend socket: {error}"))?;
        // Create owner-only directories and check canonical paths before passing them downstream.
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
        let socket = private.path().join("rpc");
        let mut child = Command::new(&self.executable)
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

// Resolve existing ancestors as well as an existing data directory. A new
// subdirectory beneath an alias to another launcher is still that launcher's data.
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
        } else if message["method"] == "launch.event" {
            let launch = serde_json::from_value(message["params"].take()).map_err(|error| {
                format!("The Sheep backend returned an invalid launch event: {error}")
            })?;
            let _ = events.try_send(Event::Launch(launch));
        }
    }
}

// Only public profile information and the short-lived user prompt cross the socket.
// Avoid Debug on login snapshots so device codes stay out of diagnostics.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Accounts {
    pub configured: bool,
    pub provider: Option<String>,
    pub accounts: Vec<Account>,
    pub active_id: String,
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
    pub status: Option<String>,
    pub skin: Option<String>,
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
        if self.skin == previous.skin {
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
                use image::{Frame, Pixel, Rgba, RgbaImage, imageops};
                let skin =
                    image::load_from_memory_with_format(&self.skin_png()?, image::ImageFormat::Png)
                        .ok()?
                        .into_rgba8();
                let &corner = skin.get_pixel(0, 0);
                let face = RgbaImage::from_fn(8, 8, |x, y| {
                    let mut pixel = Rgba([0, 0, 0, 255]);
                    for &layer in [skin.get_pixel(8 + x, 8 + y), skin.get_pixel(40 + x, 8 + y)] {
                        if corner[3] != 255 || layer != corner {
                            pixel.blend(&layer);
                        }
                    }
                    pixel.0.swap(0, 2); // GPUI expects BGRA.
                    pixel
                });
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
pub struct Library {
    pub instances: Vec<InstanceRecord>,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(rename = "modsDirectory")]
    pub mods_directory: Option<PathBuf>,
    #[serde(rename = "skinsDirectory")]
    pub skins_directory: Option<PathBuf>,
    #[serde(default, rename = "showModIssues")]
    pub show_mod_issues: bool,
}

#[derive(Deserialize)]
pub struct JavaRuntimes {
    pub paths: Vec<String>,
    pub selected: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecord {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub game_root: PathBuf,
    pub group: Option<String>,
    #[serde(default)]
    pub last_launch: u64,
    #[serde(rename = "maxMiB")]
    pub max_mib: Option<u64>,
    #[serde(rename = "minMiB")]
    pub min_mib: Option<u64>,
    #[serde(default)]
    pub playtime_seconds: u64,
    pub show_game_time: Option<bool>,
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
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub pack_platform: String,
    #[serde(default)]
    pub pack_id: String,
}

pub enum Event {
    Launch(LaunchEvent),
    Disconnected(String),
}

#[derive(Deserialize)]
pub struct LaunchEvent {
    #[serde(rename = "launchId")]
    pub id: String,
    #[serde(flatten)]
    pub state: LaunchState,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LaunchState {
    Progress {
        message: String,
        current: Option<i64>,
        total: Option<i64>,
    },
    Log {
        message: String,
    },
    Started {
        pid: u32,
        #[serde(default, rename = "quitAfterGameStop")]
        quit_after_game_stop: bool,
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
        error: Option<String>,
    },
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
mod tests {
    use super::*;

    #[test]
    fn missing_backend_fails_without_opening_the_legacy_library() {
        const CHILD_ROOT: &str = "SHEEP_MISSING_BACKEND_TEST_ROOT";
        if let Some(root) = env::var_os(CHILD_ROOT) {
            let root = PathBuf::from(root);
            let missing = root.join("bin/sheep-backend");
            let Err(error) = Configuration::detect(&root) else {
                panic!("a missing companion must cause detection to fail");
            };
            assert!(error.contains(&missing.display().to_string()), "{error}");
            assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
            assert_eq!(fs::read_dir(root.join("bin")).unwrap().count(), 1);
            assert_eq!(fs::read_dir(root.join("library")).unwrap().count(), 1);
            assert_eq!(
                fs::read_to_string(root.join("library/launcher.cfg")).unwrap(),
                "sentinel\n"
            );
            return;
        }

        // Give the subprocess an isolated HOME and config without changing the
        // environment shared by other tests in this process.
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().canonicalize().unwrap();
        fs::create_dir(root.join("library")).unwrap();
        fs::write(root.join("library/launcher.cfg"), "sentinel\n").unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        let executable = env::current_exe().unwrap();
        let isolated = root.join("bin/frontend-test");
        if fs::hard_link(&executable, &isolated).is_err() {
            fs::copy(executable, &isolated).unwrap();
        }
        let output = Command::new(isolated)
            .args([
                "--exact",
                "backend::tests::missing_backend_fails_without_opening_the_legacy_library",
                "--nocapture",
            ])
            .env(CHILD_ROOT, &root)
            .env("HOME", &root)
            .env_remove("SHEEP_BACKEND")
            .env_remove("SHEEP_DATA_DIR")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn library_deserializes_groups_playback_and_instance_overrides() {
        let library: Library = serde_json::from_value(json!({
            "groups": ["Adventure", "Empty Group"],
            "instances": [
                {
                    "id": "alpha", "name": "Alpha", "path": "/fixture/instances/alpha",
                    "group": "Adventure", "lastLaunch": 1700000000123_u64,
                    "playtimeSeconds": 3670, "maxMiB": 4096, "minMiB": 1024,
                    "locked": true, "overrideConsole": true, "showConsole": true,
                    "showConsoleOnError": false, "autoCloseConsole": true,
                    "version": "1.21.1", "icon": "grass"
                },
                {
                    "id": "beta", "name": "Beta", "path": "/fixture/instances/beta",
                    "group": null, "maxMiB": null, "minMiB": null,
                    "overrideConsole": false, "showConsole": true,
                    "showConsoleOnError": true, "autoCloseConsole": false,
                    "version": null, "icon": null
                }
            ]
        }))
        .unwrap();
        assert_eq!(library.groups, ["Adventure", "Empty Group"]);
        let [alpha, beta] = library.instances.as_slice() else {
            panic!("the backend reply should contain two instances");
        };
        assert_eq!(alpha.id, "alpha");
        assert_eq!(alpha.name, "Alpha");
        assert_eq!(alpha.path, Path::new("/fixture/instances/alpha"));
        assert_eq!(alpha.group.as_deref(), Some("Adventure"));
        assert_eq!(alpha.version.as_deref(), Some("1.21.1"));
        assert_eq!(alpha.icon.as_deref(), Some("grass"));
        assert_eq!(alpha.last_launch, 1700000000123);
        assert_eq!(alpha.playtime_seconds, 3670);
        assert_eq!((alpha.min_mib, alpha.max_mib), (Some(1024), Some(4096)));
        assert!(alpha.locked && alpha.override_console && alpha.show_console);
        assert!(!alpha.show_console_on_error && alpha.auto_close_console);

        assert_eq!(beta.group, None);
        assert_eq!(beta.version, None);
        assert_eq!(beta.icon, None);
        assert_eq!((beta.min_mib, beta.max_mib), (None, None));
        assert_eq!((beta.last_launch, beta.playtime_seconds), (0, 0));
        assert!(!beta.locked && !beta.override_console);
        assert!(beta.show_console && beta.show_console_on_error && !beta.auto_close_console);
    }

    #[test]
    fn cancel_routes_the_requested_launch_id_without_adding_a_pending_reply() {
        let (frontend, server) = UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let (backend, _events) = Backend::connect(frontend, PathBuf::new()).unwrap();

        backend.cancel("pane-2");

        let mut line = String::new();
        BufReader::new(server).read_line(&mut line).unwrap();
        let packet: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(packet["jsonrpc"], "2.0");
        assert!(packet["id"].is_u64());
        assert_eq!(packet["method"], "launch.cancel");
        assert_eq!(packet["params"], json!({"launchId": "pane-2"}));
        assert!(backend.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn routes_concurrent_responses_and_reports_disconnect() {
        let (frontend, server) = UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let (backend, events) = Backend::connect(frontend, PathBuf::new()).unwrap();
        let list = backend.queue_request("instances.list", json!({})).unwrap();
        let launch = backend
            .queue_request("launch.start", json!({ "launchId": "pane-2" }))
            .unwrap();
        let disconnected = backend
            .queue_request("launch.cancel", json!({ "launchId": "pane-1" }))
            .unwrap();

        let mut server = BufReader::new(server);
        let mut read_request = || {
            let mut line = String::new();
            server.read_line(&mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        let list_id = read_request()["id"].take();
        let launch_id = read_request()["id"].take();
        assert_eq!(read_request()["method"], "launch.cancel");
        let stream = server.get_mut();
        for message in [
            json!({"jsonrpc": "2.0", "id": launch_id, "result": {"launchId": "pane-2"}}),
            json!({"jsonrpc": "2.0", "method": "launch.event", "params": {
                "launchId": "pane-2", "type": "progress", "message": "Loading", "current": 0, "total": -1,
            }}),
            json!({"jsonrpc": "2.0", "id": list_id, "result": {"instances": []}}),
        ] {
            writeln!(stream, "{message}").unwrap();
        }
        drop(server);

        assert_eq!(
            launch.recv_blocking().unwrap().unwrap()["launchId"],
            "pane-2"
        );
        assert_eq!(
            list.recv_blocking().unwrap().unwrap()["instances"],
            json!([])
        );
        assert!(matches!(
            events.recv_blocking().unwrap(),
            Event::Launch(LaunchEvent {
                id,
                state: LaunchState::Progress { total: Some(-1), .. },
            }) if id == "pane-2"
        ));
        assert!(disconnected.recv_blocking().unwrap().is_err());
        assert!(matches!(
            events.recv_blocking().unwrap(),
            Event::Disconnected(_)
        ));
    }
}

#[cfg(test)]
mod cross_process;
