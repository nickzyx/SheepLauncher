use std::{
    future::Future,
    os::unix::fs::OpenOptionsExt,
    pin::pin,
    process::Child,
    task::{Context, Poll, Wake, Waker},
};

use super::*;

const TIMEOUT: Duration = Duration::from_secs(10);

fn complete<F: Future>(future: F) -> F::Output {
    struct Notify(thread::Thread);
    impl Wake for Notify {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(Notify(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut cx) {
            return result;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for the Rust RPC client"
        );
        thread::park_timeout(remaining);
    }
}

struct Companion {
    child: Child,
    log: Option<PathBuf>,
}

impl Companion {
    fn connect(&mut self, socket: &Path) -> (Backend, Receiver<Event>) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match UnixStream::connect(socket) {
                Ok(stream) => {
                    return Backend::connect(stream, socket.parent().unwrap().to_owned()).unwrap();
                }
                Err(error) => {
                    assert!(
                        self.child.try_wait().unwrap().is_none(),
                        "the Qt backend exited during startup: {error}"
                    );
                    assert!(
                        Instant::now() < deadline,
                        "could not connect to the Qt backend: {error}"
                    );
                    thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    fn verify_stopped(&mut self) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "the Qt backend exited with {status}");
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the Qt backend did not exit after disconnect"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if thread::panicking()
            && let Some(path) = &self.log
            && let Ok(output) = fs::read_to_string(path)
        {
            eprintln!("Qt backend output:\n{output}");
        }
    }
}

fn request(backend: &Backend, method: &str, params: Value) -> Value {
    complete(backend.request(method, params)).unwrap_or_else(|error| panic!("{method}: {error}"))
}

fn instance<'a>(library: &'a Library, id: &str) -> &'a InstanceRecord {
    library
        .instances
        .iter()
        .find(|record| record.id == id)
        .unwrap()
}

#[test]
fn rust_rpc_client_manages_a_local_library_and_shuts_down() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        eprintln!("Set SHEEP_TEST_BACKEND to run the cross-process smoke test");
        return;
    };
    let executable = PathBuf::from(executable).canonicalize().unwrap();
    let fixture = tempfile::Builder::new()
        .prefix("sheep-rust-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let home = root.join("home");
    let data = root.join("data");
    let socket = root.join("rpc");
    fs::create_dir(&home).unwrap();

    let source = data.join("instances/Seed");
    let game = Path::new(".minecraft");
    let marker = game.join("synthetic.txt");
    fs::create_dir_all(source.join(game)).unwrap();
    fs::write(source.join(&marker), "source data").unwrap();
    fs::write(
        source.join("instance.cfg"),
        "InstanceType=OneSix\nname=Seed\niconKey=grass\nlastLaunchTime=1700000000123\n\
         totalTimePlayed=420\nOverrideConsole=true\nShowConsole=true\n",
    )
    .unwrap();
    fs::write(
        source.join("mmc-pack.json"),
        json!({"formatVersion": 1, "components": [
            {"uid": "net.minecraft", "version": "1.21.1", "important": true}
        ]})
        .to_string(),
    )
    .unwrap();

    let meta = data.join("meta/net.minecraft");
    fs::create_dir_all(&meta).unwrap();
    fs::write(
        meta.join("index.json"),
        json!({"formatVersion": 1, "uid": "net.minecraft", "name": "Minecraft", "versions": [
            {"version": "1.21.1", "type": "release", "recommended": true, "releaseTime": "2024-08-08T00:00:00Z"}
        ]})
        .to_string(),
    )
    .unwrap();
    fs::write(
        data.join("sheeplauncher.cfg"),
        "MetaURLOverride=http://127.0.0.1:1\n",
    )
    .unwrap();

    let log = root.join("backend.log");
    let mut companion = Companion {
        child: Command::new(executable)
            .arg("--socket")
            .arg(&socket)
            .arg("--data")
            .arg(&data)
            .env("HOME", home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(fs::File::create(&log).unwrap()))
            .spawn()
            .unwrap(),
        log: Some(log),
    };
    let backend = companion.connect(&socket).0;
    assert_eq!(
        request(&backend, "hello", json!({"version": 1})),
        json!({"version": 1})
    );
    let lock = data.join(".sheep.lock");
    assert!(lock.is_file());
    let empty = complete(backend.accounts("accounts.list", json!({}))).unwrap();
    assert!(empty.accounts.is_empty() && empty.active_id.is_empty() && empty.login.is_none());
    if !empty.configured {
        assert!(
            complete(backend.accounts("accounts.login", json!({"loginId": "disabled"}))).is_err()
        );
    }
    assert!(!data.join("accounts.json").exists());

    let library = complete(backend.instances()).unwrap();
    assert!(library.groups.is_empty());
    assert_eq!(library.instances.len(), 1);
    let original = instance(&library, "Seed");
    assert_eq!(original.name, "Seed");
    assert_eq!(original.path, source);
    assert_eq!(original.icon.as_deref(), Some("grass"));
    assert_eq!(original.version.as_deref(), Some("1.21.1"));
    assert_eq!(original.last_launch, 1700000000123);
    assert_eq!(original.playtime_seconds, 420);
    assert_eq!((original.min_mib, original.max_mib), (None, None));
    assert!(original.override_console && original.show_console && !original.locked);

    let catalog = complete(backend.versions(false)).unwrap();
    let versions = catalog.versions;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].version, "1.21.1");
    assert_eq!(versions[0].kind, "release");
    assert!(versions[0].recommended);
    assert_eq!(versions[0].release_time, "2024-08-08T00:00:00Z");

    assert_eq!(
        request(
            &backend,
            "instances.memory",
            json!({
                "instanceId": "Seed", "minMiB": 256, "maxMiB": 2048,
            })
        ),
        json!({})
    );
    let library = complete(backend.instances()).unwrap();
    let original = instance(&library, "Seed");
    assert_eq!(
        (original.min_mib, original.max_mib),
        (Some(256), Some(2048))
    );
    assert_eq!(
        request(
            &backend,
            "instances.memory",
            json!({
                "instanceId": "Seed", "maxMiB": null,
            })
        ),
        json!({})
    );

    assert_eq!(
        request(&backend, "groups.create", json!({"name": "Before"})),
        json!({})
    );
    assert_eq!(
        request(
            &backend,
            "instances.group",
            json!({
                "instanceId": "Seed", "group": "Before",
            })
        ),
        json!({})
    );
    let duplicate = request(
        &backend,
        "instances.copy",
        json!({"instanceId": "Seed", "name": "Duplicate"}),
    );
    let copy_id = duplicate["id"].as_str().unwrap();
    assert_ne!(copy_id, "Seed");
    assert_eq!(
        request(
            &backend,
            "groups.rename",
            json!({"name": "Before", "newName": "After"})
        ),
        json!({})
    );

    let library = complete(backend.instances()).unwrap();
    assert_eq!(library.groups, ["After"]);
    assert_eq!(library.instances.len(), 2);
    let original = instance(&library, "Seed");
    let copy = instance(&library, copy_id);
    assert_eq!((original.min_mib, original.max_mib), (None, None));
    assert_eq!(original.group.as_deref(), Some("After"));
    assert_eq!(copy.group.as_deref(), Some("After"));
    assert_eq!(copy.name, "Duplicate");
    assert_eq!(copy.version, original.version);
    assert_eq!((copy.last_launch, copy.playtime_seconds), (0, 0));
    assert_eq!(copy.path, data.join("instances").join(copy_id));
    assert_eq!(
        fs::read_to_string(copy.path.join(&marker)).unwrap(),
        "source data"
    );
    fs::write(copy.path.join(&marker), "copy only").unwrap();
    assert_eq!(
        fs::read_to_string(source.join(&marker)).unwrap(),
        "source data"
    );

    verify_editor(&backend, &source);
    verify_local_mod_import(&backend, &source, &root.join("Downloads"));
    backend.disconnect();
    companion.verify_stopped();
    assert!(!lock.exists());
    assert!(!data.join("accounts.json").exists());
}

fn verify_local_mod_import(backend: &Backend, instance: &Path, downloads: &Path) {
    fs::create_dir(downloads).unwrap();
    let selected = downloads.join("selected.jar");
    fs::write(&selected, "selected").unwrap();
    fs::write(downloads.join("unrelated.jar"), "unrelated").unwrap();
    request(
        backend,
        "settings.update",
        json!({"changes":{"DownloadsDir":downloads,"MoveModsFromDownloadsDir":"true",
                          "DownloadsDirWatchRecursive":"true"}}),
    );
    let listed = request(
        backend,
        "instances.content",
        json!({"instanceId":"Seed","section":"mods","downloadCandidates":true}),
    );
    let mods = instance.join(".minecraft/mods");
    assert_eq!(listed["directory"], json!(mods));
    assert!(listed.get("move").is_none());

    request(
        backend,
        "instances.content.update",
        json!({"instanceId":"Seed","section":"mods","action":"add","paths":[selected]}),
    );
    assert_eq!(fs::read_to_string(&selected).unwrap(), "selected");
    assert_eq!(
        fs::read_to_string(mods.join("selected.jar")).unwrap(),
        "selected"
    );
    assert!(!mods.join("unrelated.jar").exists());

    for (name, depends) in [("parent", json!({"child":"*"})), ("child", json!({}))] {
        let file = fs::File::create(mods.join(format!("{name}.jar"))).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        serde_json::to_writer(
            &mut archive,
            &json!({"schemaVersion":1,"id":name,"name":name,"version":"1.0.0","depends":depends}),
        )
        .unwrap();
        archive.finish().unwrap();
    }
    let mut change = json!({"instanceId":"Seed","section":"mods","action":"enable",
                            "enabled":false,"ids":["child.jar"]});
    let prompt = request(backend, "instances.content.update", change.clone());
    assert!(prompt["confirmation"]["token"].is_string());
    assert!(mods.join("child.jar").exists());
    change["applyRelated"] = json!(true);
    change["confirmationToken"] = prompt["confirmation"]["token"].clone();
    request(backend, "instances.content.update", change);
    assert!(mods.join("parent.jar.disabled").exists());
    assert!(mods.join("child.jar.disabled").exists());
}

fn fixture_backend(executable: &Path, root: &Path) -> (Companion, Backend, Receiver<Event>) {
    let socket = root.join("rpc");
    let mut companion = Companion {
        child: Command::new(executable)
            .arg("--socket")
            .arg(&socket)
            .arg("--data")
            .arg(root.join("data"))
            .env("HOME", root.join("home"))
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
        log: None,
    };
    let (backend, events) = companion.connect(&socket);
    assert_eq!(
        request(&backend, "hello", json!({"version": 1})),
        json!({"version": 1})
    );
    (companion, backend, events)
}

#[test]
fn single_instance_helper_routes_requests_to_the_matching_data_directory() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        eprintln!("Set SHEEP_TEST_BACKEND to run the single-instance transport test");
        return;
    };
    let executable = PathBuf::from(executable).canonicalize().unwrap();
    let fixture = tempfile::Builder::new()
        .prefix("sheep-peer-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let first = root.join("first");
    let second = root.join("second");
    for directory in [&first, &second] {
        fs::DirBuilder::new().mode(0o700).create(directory).unwrap();
        fs::create_dir(directory.join("data")).unwrap();
        fs::create_dir(directory.join("home")).unwrap();
    }
    let forward = |directory: &Path, payload: &[u8]| {
        let mut child = Command::new(&executable)
            .arg("--forward-open")
            .arg(directory.join("data"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(payload).unwrap();
        child
    };
    let receive = |events: &Receiver<Event>| {
        let Event::Open(request) = complete(events.recv()).unwrap() else {
            panic!("Expected a forwarded open request");
        };
        serde_json::to_value(request).unwrap()
    };

    // The secondary already has the data path before the backend lock or peer exists.
    let mut early = forward(&first, br#"{"command":"activate"}"#);
    thread::sleep(Duration::from_millis(100));
    assert!(early.try_wait().unwrap().is_none());
    let (mut first_companion, first_backend, first_events) = fixture_backend(&executable, &first);
    assert!(early.wait().unwrap().success());
    assert_eq!(receive(&first_events), json!({"command": "activate"}));

    let (mut second_companion, second_backend, second_events) =
        fixture_backend(&executable, &second);
    let imports = json!({
        "command":"import",
        "urls":["file:///synthetic/pack.zip", "https://example.test/pack.mrpack"],
    });
    let launch = json!({
        "command":"launch", "id":"Second Instance", "profile":"FixturePlayer",
        "world":"Synthetic World", "offline":"FixtureOffline",
    });
    let shortcut = json!({
        "command":"shortcut", "uuid":"11111111111141118111111111111111",
        "profile":"22222222222242228222222222222222", "server":"example.test",
    });
    for (directory, events, expected) in [
        (&first, &first_events, imports),
        (&second, &second_events, launch),
        (&first, &first_events, shortcut),
    ] {
        let status = forward(directory, &serde_json::to_vec(&expected).unwrap())
            .wait()
            .unwrap();
        assert!(status.success());
        assert_eq!(receive(events), expected);
    }

    let legacy = Command::new(&executable)
        .arg("--forward-shortcut")
        .arg(second.join("data"))
        .args([
            "--request",
            r#"{"uuid":"33333333333343338333333333333333","profile":null,"world":null,"server":null}"#,
        ])
        .status()
        .unwrap();
    assert!(legacy.success());
    assert_eq!(
        receive(&second_events),
        json!({"command":"shortcut", "uuid":"33333333333343338333333333333333"})
    );

    for invalid in [
        br#"{"command":"activate","extra":true}"#.to_vec(),
        br#"{"command":"accounts.list"}"#.to_vec(),
        br#"{"command":"import","urls":["ftp://example.test/pack.zip"]}"#.to_vec(),
        br#"{"command":"launch","id":"Seed","world":"../Other"}"#.to_vec(),
        br#"{"command":"shortcut","uuid":"bad"}"#.to_vec(),
        b"{".to_vec(),
        vec![b' '; 256 * 1024 + 1],
    ] {
        assert_eq!(forward(&first, &invalid).wait().unwrap().code(), Some(2));
    }
    for (backend, events, companion) in [
        (&first_backend, &first_events, &mut first_companion),
        (&second_backend, &second_events, &mut second_companion),
    ] {
        request(backend, "hello", json!({"version": 1}));
        assert!(matches!(
            events.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));
        backend.disconnect();
        companion.verify_stopped();
    }
}

#[test]
fn wardrobe_uses_prism_skin_directory() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        return;
    };
    let fixture = tempfile::Builder::new()
        .prefix("sheep-skins-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    for folder in ["home", "data"] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join(folder))
            .unwrap();
    }
    let (mut companion, backend, _events) = fixture_backend(Path::new(&executable), &root);
    let wardrobe = root.join("custom-skins");
    request(
        &backend,
        "settings.update",
        json!({"changes":{"SkinsDir":wardrobe}}),
    );
    let source = root.join("local-slim.png");
    let bytes = include_bytes!("../../resources/skins/textures/Alex_Slim.png");
    fs::write(&source, bytes).unwrap();
    let imported = request(&backend, "skins.import", json!({"path":source}));
    assert_eq!(imported["model"], "SLIM");
    assert!(wardrobe.join("local-slim.png").is_file());
    let list = request(&backend, "skins.list", json!({}));
    assert_eq!(list["items"], json!([imported]));
    let output = root.join("export.png");
    let export = json!({"path":output,"png":imported["png"]});
    request(&backend, "skins.export", export.clone());
    assert_eq!(fs::read(output).unwrap(), bytes.as_slice());
    assert!(complete(backend.request("skins.export", export)).is_err());
    let mut rename = imported.clone();
    rename["name"] = json!("Renamed");
    let index = wardrobe.join("index.json");
    fs::write(&index, b"invalid index").unwrap();
    assert!(complete(backend.request("skins.rename", rename.clone())).is_err());
    assert!(!wardrobe.join("Renamed.png").exists());
    let mut confirmed = imported.clone();
    confirmed["confirmed"] = json!(true);
    assert!(complete(backend.request("skins.delete", confirmed)).is_err());
    assert_eq!(
        fs::read(wardrobe.join("local-slim.png")).unwrap(),
        bytes.as_slice()
    );
    assert_eq!(fs::read(&index).unwrap(), b"invalid index");
    fs::remove_file(index).unwrap();

    let renamed = request(&backend, "skins.rename", rename);
    assert!(!wardrobe.join("local-slim.png").exists());
    assert_eq!(
        fs::read(wardrobe.join("Renamed.png")).unwrap(),
        bytes.as_slice()
    );
    assert_eq!(renamed["model"], "SLIM");
    assert_eq!(
        request(&backend, "skins.list", json!({}))["items"],
        json!([renamed])
    );

    let mut deletion = renamed.clone();
    assert!(complete(backend.request("skins.delete", deletion.clone())).is_err());
    deletion["confirmed"] = json!(true);
    deletion["png"] = json!("");
    assert!(complete(backend.request("skins.delete", deletion.clone())).is_err());
    assert_eq!(
        fs::read(wardrobe.join("Renamed.png")).unwrap(),
        bytes.as_slice()
    );
    deletion["png"] = renamed["png"].clone();
    request(&backend, "skins.delete", deletion);
    assert!(!wardrobe.join("Renamed.png").exists());
    assert_eq!(
        request(&backend, "skins.list", json!({}))["items"],
        json!([])
    );
    backend.disconnect();
    companion.verify_stopped();
}

#[test]
fn global_settings_are_validated_redacted_and_persisted() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        return;
    };
    let executable = PathBuf::from(executable).canonicalize().unwrap();
    let fixture = tempfile::Builder::new()
        .prefix("sheep-settings-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    for folder in ["home", "data"] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join(folder))
            .unwrap();
    }
    let seed = root.join("data/secondary/Seed");
    fs::create_dir_all(seed.join(".minecraft")).unwrap();
    fs::write(
        seed.join("instance.cfg"),
        "InstanceType=OneSix\nname=Seed\n",
    )
    .unwrap();
    fs::write(
        seed.join("mmc-pack.json"),
        r#"{"formatVersion":1,"components":[]}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink(root.join("home"), root.join("data/link")).unwrap();
    let (mut companion, backend, _events) = fixture_backend(&executable, &root);
    let updated = request(
        &backend,
        "settings.update",
        json!({"changes":{
            "RequestTimeout":"27", "ProxyType":"None", "ProxyPass":"synthetic-password",
            "InstanceDir":"primary", "AdditionalInstanceDirs":"[\"secondary\"]",
            "CentralModsDir":"shared/mods", "SkinsDir":root.join("custom-skins"),
            "MaxMemAlloc":"4096", "RecordGameTime":"false",
            "ResourceURLOverride":"http://example.invalid:80/cache?custom=1#section",
            "LegacyFMLLibsURLOverride":"http://[::1]:8080/cache",
            "JvmArgs":"-Dfirst=true\n-Dsecond=true"
        }}),
    );
    let library = complete(backend.instances()).unwrap();
    assert_eq!(instance(&library, "Seed").name, "Seed");
    assert_eq!(library.mods_directory, Some(root.join("data/shared/mods")));
    assert_eq!(library.skins_directory, Some(root.join("custom-skins")));
    assert!(!updated.to_string().contains("synthetic-password"));
    assert_eq!(updated["values"]["ProxyPass"], "••••••••");
    assert_eq!(
        updated["values"]["ResourceURLOverride"],
        "https://example.invalid:80/cache/?custom=1#section"
    );
    assert_eq!(
        updated["values"]["LegacyFMLLibsURLOverride"],
        "http://[::1]:8080/cache/"
    );
    assert_eq!(updated["values"]["JvmArgs"], "-Dfirst=true -Dsecond=true");
    for invalid in [
        json!({"RequestTimeout":"5","ProxyPort":"66000"}),
        json!({"JvmArgs":"-Xmx4G"}),
        json!({"InstanceDir":"../home"}),
        json!({"InstanceDir":"link/games"}),
        json!({"InstanceDir":"secondary"}),
        json!({"InstanceDir":"assets"}),
        json!({"MinMemAlloc":"8192"}),
        json!({"accounts":"unsupported"}),
    ] {
        assert!(complete(backend.request("settings.update", json!({"changes":invalid}))).is_err());
    }
    backend.disconnect();
    companion.verify_stopped();
    let (mut companion, backend, _events) = fixture_backend(&executable, &root);
    let snapshot = request(&backend, "settings.get", json!({}));
    assert!(!snapshot.to_string().contains("synthetic-password"));
    let values = &snapshot["values"];
    assert_eq!(values["RequestTimeout"], "27");
    assert_eq!(values["InstanceDir"], "primary");
    assert_eq!(values["MaxMemAlloc"], "4096");
    assert_eq!(values["RecordGameTime"], "false");
    assert_eq!(values["ProxyPass"], "••••••••");
    let cleared = request(
        &backend,
        "settings.update",
        json!({"changes":{"ProxyPass":""}}),
    );
    assert_eq!(cleared["values"]["ProxyPass"], "");
    backend.disconnect();
    companion.verify_stopped();
}

#[test]
fn library_reports_loader_without_launching() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        eprintln!("Set SHEEP_TEST_BACKEND to run the loader metadata test");
        return;
    };
    let fixture = tempfile::Builder::new()
        .prefix("sheep-icons-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let data = root.join("data");
    for path in [root.join("home"), data.clone()] {
        fs::DirBuilder::new().mode(0o700).create(path).unwrap();
    }
    let source = data.join("instances/Seed");
    fs::create_dir_all(source.join(".minecraft")).unwrap();
    fs::write(
        source.join("instance.cfg"),
        "InstanceType=OneSix\nname=Custom name\n",
    )
    .unwrap();
    fs::write(
        source.join("mmc-pack.json"),
        json!({"formatVersion":1,"components":[
            {"uid":"net.minecraft", "version":"1.21.1","important":true},
            {"uid":"net.fabricmc.fabric-loader","version":"0.16.0"}
        ]})
        .to_string(),
    )
    .unwrap();
    fs::write(
        data.join("sheeplauncher.cfg"),
        "MetaURLOverride=http://127.0.0.1:1\n",
    )
    .unwrap();

    let (mut companion, backend, _events) =
        fixture_backend(&PathBuf::from(executable).canonicalize().unwrap(), &root);
    let library = complete(backend.instances()).unwrap();
    let seed = instance(&library, "Seed");
    assert_eq!(seed.loaders, ["fabric"]);
    backend.disconnect();
    companion.verify_stopped();
}

#[test]
fn rust_rpc_client_manages_accounts_and_fails_closed_on_launch() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        eprintln!("Set SHEEP_TEST_BACKEND to run the cross-process account test");
        return;
    };
    let executable = PathBuf::from(executable).canonicalize().unwrap();
    let fixture = tempfile::Builder::new()
        .prefix("sheep-accounts-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let data = root.join("data");
    for path in [root.join("home"), data.clone()] {
        fs::DirBuilder::new().mode(0o700).create(path).unwrap();
    }

    let source = data.join("instances/Seed");
    fs::create_dir_all(source.join(".minecraft")).unwrap();
    fs::write(
        source.join("instance.cfg"),
        "InstanceType=OneSix\nname=Seed\n",
    )
    .unwrap();
    fs::write(
        source.join("mmc-pack.json"),
        json!({"formatVersion": 1, "components": [
            {"uid": "net.minecraft", "version": "1.21.1", "important": true}
        ]})
        .to_string(),
    )
    .unwrap();
    fs::write(
        data.join("sheeplauncher.cfg"),
        "MSAClientIDOverride=00000000-0000-4000-8000-000000000001\n\
         MetaURLOverride=http://127.0.0.1:1\n",
    )
    .unwrap();

    const OWNER: &str = "1111111111114111811111111111111a";
    const GUEST: &str = "2222222222224222822222222222222b";
    let profile = |id: &str, name: &str, owned: bool, active: bool| {
        json!({
            "type": "MSA",
            "active": active,
            "msa-client-id": "00000000-0000-4000-8000-000000000002",
            "profile": {
                "id": id.to_uppercase(),
                "name": name,
                "skin": {"id": "", "url": "", "variant": "classic"},
                "capes": []
            },
            "entitlement": {"ownsMinecraft": owned, "canPlayMinecraft": owned}
        })
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut owner_row = profile(OWNER, "FixtureOwner", true, true);
    let mut cape_png = io::Cursor::new(Vec::new());
    image::RgbaImage::new(64, 32)
        .write_to(&mut cape_png, image::ImageFormat::Png)
        .unwrap();
    owner_row["profile"]["capes"] = json!([{
        "id": "test", "alias": "Test Cape", "url": "", "data": STANDARD.encode(cape_png.get_ref())
    }]);
    owner_row["profile"]["cape"] = json!("test");
    let store = data.join("accounts.json");
    let mut account_file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&store)
        .unwrap();
    serde_json::to_writer(
        &mut account_file,
        &json!({"formatVersion": 3, "accounts": [
            owner_row,
            profile(GUEST, "FixtureGuest", false, false)
        ]}),
    )
    .unwrap();
    drop(account_file);

    let (mut companion, backend, _) = fixture_backend(&executable, &root);
    let listed = complete(backend.accounts("accounts.list", json!({}))).unwrap();
    for (method, params) in [
        ("accounts.login", json!({"loginId": ""})),
        (
            "accounts.login",
            json!({"loginId": "invalid-target", "accountId": 1}),
        ),
        (
            "accounts.login",
            json!({"loginId": "unknown-target", "accountId": "3333333333334333833333333333333c"}),
        ),
        ("accounts.cancel", json!({"loginId": "unknown"})),
        ("accounts.select", json!({"accountId": "unknown"})),
        ("accounts.remove", json!({"accountId": ""})),
        ("accounts.addOffline", json!({"name": "ab"})),
        ("accounts.addOffline", json!({"name": "NoOwner"})),
    ] {
        assert!(complete(backend.accounts(method, params)).is_err());
    }
    assert!(listed.configured);
    assert!(listed.login.is_none());
    assert_eq!(listed.accounts.len(), 2);
    let owner = listed.active().unwrap();
    assert_eq!(owner.id, OWNER);
    assert_eq!(owner.name, "FixtureOwner");
    assert!(owner.owns_minecraft);
    assert_eq!(
        complete(backend.cape(OWNER, "test")).unwrap(),
        cape_png.into_inner()
    );
    assert!(complete(backend.cape(GUEST, "test")).is_err());
    let guest = listed
        .accounts
        .iter()
        .find(|account| account.id == GUEST)
        .unwrap();
    assert_eq!(guest.name, "FixtureGuest");
    assert!(!guest.owns_minecraft);
    let public = request(&backend, "accounts.list", json!({}));
    assert!(
        public["accounts"]
            == json!([
                {"id": OWNER, "name": "FixtureOwner", "ownsMinecraft": true, "capes": [{"id":"test","name":"Test Cape","active":true}], "status": "Expired", "launchEligible": false, "offline": false, "skinVariant": "CLASSIC"},
                {"id": GUEST, "name": "FixtureGuest", "ownsMinecraft": false, "capes": [], "status": "Expired", "launchEligible": false, "offline": false, "skinVariant": "CLASSIC"}
            ]),
        "account RPC returned an unexpected profile snapshot"
    );
    let selected =
        complete(backend.accounts("accounts.select", json!({"accountId": GUEST}))).unwrap();
    assert_eq!(selected.active().unwrap().id, GUEST);
    backend.disconnect();
    companion.verify_stopped();

    let (mut companion, backend, events) = fixture_backend(&executable, &root);
    let saved = complete(backend.accounts("accounts.list", json!({}))).unwrap();
    assert_eq!(saved.active().unwrap().id, GUEST);
    assert!(complete(backend.accounts("accounts.refresh", json!({"accountId": GUEST}))).is_err());
    complete(backend.accounts("accounts.select", json!({"accountId": OWNER}))).unwrap();
    for (id, expected_error) in [
        (json!(GUEST), "active Minecraft account has changed"),
        (json!(""), "active Minecraft account has changed"),
        (json!(42), "accountId must be a string"),
    ] {
        let rejected = complete(backend.request(
            "launch.start",
            json!({"instanceId": "Seed", "launchId": "rejected", "accountId": id}),
        ));
        assert!(matches!(rejected, Err(ref error) if error.contains(expected_error)));
    }
    let overridden = complete(backend.request(
        "launch.start",
        json!({"instanceId": "Seed", "launchId": "overridden", "accountId": OWNER, "username": "Demo"}),
    ));
    assert!(
        matches!(overridden, Err(ref error) if error.contains("supplies the Minecraft username"))
    );

    for name in [
        Value::Null,
        json!(42),
        json!("ab"),
        json!("Name\n"),
        json!("Toolong1234567890"),
    ] {
        let rejected = complete(backend.request(
            "launch.start",
            json!({"instanceId": "Seed", "launchId": "invalid-name", "accountId": OWNER, "offlineName": name}),
        ));
        assert!(matches!(rejected, Err(ref error) if error.contains("for the offline name")));
    }
    for params in [
        json!({"instanceId": "Seed", "launchId": "invalid-session", "accountId": OWNER}),
        json!({"instanceId": "Seed", "launchId": "invalid-offline-session", "accountId": OWNER, "offlineName": "FixtureOffline"}),
    ] {
        let launch_id = params["launchId"].as_str().unwrap().to_owned();
        assert_eq!(
            request(&backend, "launch.start", params),
            json!({"launchId": launch_id})
        );
        let Ok(Event::Launch(event)) = complete(events.recv()) else {
            panic!("Expected account recovery before launching");
        };
        assert_eq!(event.id, launch_id);
        assert!(matches!(
            event.state,
            LaunchState::Exited {
                exit_code: Some(-1),
                error: Some(error),
                account_recovery: Some(AccountRecovery::Reauthenticate { account_id }),
            } if error.contains("signed in again") && account_id == OWNER
        ));
    }
    complete(backend.accounts("accounts.select", json!({"accountId": ""}))).unwrap();
    assert_eq!(
        request(
            &backend,
            "launch.start",
            json!({"instanceId": "Seed", "launchId": "missing-session", "accountId": ""}),
        ),
        json!({"launchId": "missing-session"})
    );
    let Ok(Event::Launch(event)) = complete(events.recv()) else {
        panic!("Expected sign-in recovery before launching");
    };
    assert_eq!(event.id, "missing-session");
    assert!(matches!(
        event.state,
        LaunchState::Exited {
            exit_code: Some(-1),
            account_recovery: Some(AccountRecovery::SignIn),
            ..
        }
    ));
    assert!(events.try_recv().is_err());

    let removed =
        complete(backend.accounts("accounts.remove", json!({"accountId": OWNER}))).unwrap();
    assert!(removed.active().is_none());
    assert_eq!(removed.accounts.len(), 1);
    assert_eq!(removed.accounts[0].id, GUEST);
    backend.disconnect();
    companion.verify_stopped();

    let (mut companion, backend, _) = fixture_backend(&executable, &root);
    let saved = complete(backend.accounts("accounts.list", json!({}))).unwrap();
    assert!(saved.active_id.is_empty());
    assert_eq!(saved.accounts.len(), 1);
    assert_eq!(saved.accounts[0].id, GUEST);
    assert_eq!(
        fs::metadata(&store).unwrap().permissions().mode() & 0o777,
        0o600
    );
    backend.disconnect();
    companion.verify_stopped();

    fs::write(&store, b"broken").unwrap();
    let (mut companion, backend, _) = fixture_backend(&executable, &root);
    assert!(complete(backend.accounts("accounts.list", json!({}))).is_err());
    assert!(
        complete(backend.request(
            "launch.start",
            json!({"instanceId":"Seed","launchId":"broken-store"})
        ))
        .is_err()
    );
    backend.disconnect();
    companion.verify_stopped();
    assert_eq!(fs::read(&store).unwrap(), b"broken");
}

fn verify_editor(backend: &Backend, source: &Path) {
    let params = json!({"instanceId":"Seed"});
    let settings = request(backend, "instances.settings", params.clone());
    assert_eq!(settings["values"]["OverrideMemory"], false);
    assert_eq!(settings["values"]["ShowConsole"], true);
    assert_eq!(settings["capabilities"]["paneWindowManaged"], true);
    let updated = request(
        backend,
        "instances.settings.update",
        json!({
            "instanceId":"Seed", "changes":{"OverrideMemory":true,"MinMemAlloc":512,"MaxMemAlloc":3072,
            "OverrideEnv":true,"Env":{"EDITOR_TEST":"test value"},"OverrideGameTime":true,"CountGameTime":false,
            "ShowConsole":false}
        }),
    );
    assert_eq!(updated["values"]["Env"]["EDITOR_TEST"], "test value");
    let view = complete(backend.instances()).unwrap();
    let saved = instance(&view, "Seed");
    assert_eq!(saved.max_mib, Some(3072));
    assert_eq!(saved.count_game_time, Some(false));
    assert!(!saved.show_console);
    for method in ["instances.settings", "instances.settings.update"] {
        assert!(
            complete(backend.request(
                method,
                json!({"instanceId":"Seed",
            "changes":{"MaxMemAlloc":4096,"Env":[]}})
            ))
            .is_err()
        );
    }
    assert_eq!(
        request(backend, "instances.settings", params.clone())["values"]["MaxMemAlloc"],
        3072
    );
    let reset = request(
        backend,
        "instances.settings.update",
        json!({"instanceId":"Seed","changes":{"OverrideMemory":false}}),
    );
    assert_eq!(
        reset["values"]["MaxMemAlloc"],
        settings["defaults"]["MaxMemAlloc"]
    );
    let profile = request(backend, "instances.versions", params);
    assert_eq!(profile["components"][0]["uid"], "net.minecraft");
    assert_eq!(profile["components"][0]["version"], "1.21.1");

    let mods = source.join(".minecraft/mods");
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("test.jar"), "fixture").unwrap();
    let edit = json!({"instanceId":"Seed","section":"mods","action":"enable","enabled":false,"ids":["test.jar"]});
    assert!(complete(backend.request("instances.content", edit.clone())).is_err());
    assert!(mods.join("test.jar").is_file());
    request(backend, "instances.content.update", edit);
    let listed = request(
        backend,
        "instances.content",
        json!({"instanceId":"Seed","section":"mods"}),
    );
    assert_eq!(listed["items"][0]["enabled"], false);
    let index = mods.join(".index");
    fs::create_dir_all(&index).unwrap();
    let metadata = |version: &str| {
        format!(
            r#"
name = "Test"
filename = "test.jar"
side = "both"
x-prismlauncher-mc-versions = ["{version}"]
[download]
mode = "url"
url = "https://example.invalid/test.jar"
hash-format = "sha1"
hash = "fixture"
[update.modrinth]
mod-id = "fixture"
version = "v1"
"#
        )
    };
    fs::write(index.join("test.pw.toml"), metadata("1.19.4")).unwrap();
    let issue = || {
        request(
            backend,
            "instances.content",
            json!({"instanceId":"Seed","section":"mods"}),
        )["items"][0]["detail"]
            .clone()
    };
    assert!(issue().is_null());
    request(
        backend,
        "settings.update",
        json!({"changes":{"ShowModIncompat":"true"}}),
    );
    assert!(
        issue()
            .as_str()
            .is_some_and(|label| label.contains("1.21.1"))
    );
    request(
        backend,
        "settings.update",
        json!({"changes":{"ModMetadataDisabled":"true"}}),
    );
    assert!(issue().is_null());
    fs::write(index.join("test.pw.toml"), metadata("1.21.1")).unwrap();
    request(
        backend,
        "settings.update",
        json!({"changes":{"ModMetadataDisabled":"false"}}),
    );
    assert!(issue().is_null());
    assert_eq!(
        fs::read_to_string(mods.join("test.jar.disabled")).unwrap(),
        "fixture"
    );
    assert!(
        complete(backend.request(
            "instances.content.update",
            json!({"instanceId":"Seed","section":"mods",
        "action":"enable","ids":["../instance.cfg"],"enabled":true})
        ))
        .is_err()
    );
    request(
        backend,
        "instances.content.update",
        json!({"instanceId":"Seed","section":"servers",
        "action":"add","name":"Test server","address":"example.invalid","resourcePolicy":"never"}),
    );
    let servers = request(
        backend,
        "instances.content",
        json!({"instanceId":"Seed","section":"servers"}),
    );
    assert_eq!(servers["items"][0]["resourcePolicy"], "never");
}

#[test]
fn prism_creates_modded_instances_and_rejects_invalid_choices() {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        return;
    };
    let fixture = tempfile::Builder::new()
        .prefix("sheep-loaders-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    for folder in ["home", "data"] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join(folder))
            .unwrap();
    }
    let data = root.join("data");
    fs::write(
        data.join("sheeplauncher.cfg"),
        "MetaURLOverride=http://127.0.0.1:1\n",
    )
    .unwrap();
    let loaders = [
        ("net.neoforged", "NeoForge"),
        ("net.minecraftforge", "Forge"),
        ("com.mumfrey.liteloader", "LiteLoader"),
        ("net.fabricmc.fabric-loader", "Fabric"),
        ("org.quiltmc.quilt-loader", "Quilt"),
    ];
    let write_index = |uid: &str, versions: Value| {
        let dir = data.join("meta").join(uid);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.json"),
            json!({"formatVersion":1,"uid":uid,"name":uid,"versions":versions}).to_string(),
        )
        .unwrap();
    };
    let release = |version: &str| json!({"version":version,"type":"release","releaseTime":"2024-08-08T00:00:00Z"});
    write_index(
        "net.minecraft",
        json!([release("1.21.1"), release("1.8.9")]),
    );
    for (uid, _) in loaders {
        let mut supported = release("2.0");
        supported["recommended"] = json!(true);
        supported["requires"] = json!([{"uid":"net.minecraft","equals":"1.21.1"}]);
        let mut other = release("1.0");
        other["requires"] = json!([{"uid":"net.minecraft","equals":"1.12.2"}]);
        write_index(uid, json!([supported, other]));
    }
    let (mut companion, backend, _events) = fixture_backend(Path::new(&executable), &root);
    let catalog = complete(backend.versions(false)).unwrap();
    assert_eq!(catalog.loaders.len(), loaders.len());
    for (uid, name) in loaders {
        assert!(
            catalog
                .loaders
                .iter()
                .any(|l| l.uid == uid && l.name == name)
        );
        let result = request(
            &backend,
            "versions.loader",
            json!({"uid":uid,"version":"1.21.1"}),
        );
        assert_eq!(result["choices"].as_array().unwrap().len(), 1);
        assert_eq!(result["choices"][0]["version"], "2.0");
        let mut params = json!({"name":name,"group":"Modded","version":"1.21.1","loader":uid,"loaderVersion":"1.0"});
        assert!(complete(backend.request("instances.create", params.clone())).is_err());
        params["loaderVersion"] = json!("2.0");
        let created = request(&backend, "instances.create", params);
        let pack = data
            .join("instances")
            .join(created["id"].as_str().unwrap())
            .join("mmc-pack.json");
        let manifest: Value = serde_json::from_slice(&fs::read(pack).unwrap()).unwrap();
        let components = manifest["components"].as_array().unwrap();
        assert!(
            components
                .iter()
                .any(|c| c["uid"] == uid && c["version"] == "2.0")
        );
        assert!(
            components
                .iter()
                .any(|c| c["uid"] == "net.minecraft" && c["version"] == "1.21.1")
        );
    }
    for uid in ["net.fabricmc.fabric-loader", "org.quiltmc.quilt-loader"] {
        let result = request(
            &backend,
            "versions.loader",
            json!({"uid":uid,"version":"1.8.9"}),
        );
        assert_eq!(result["choices"], json!([]));
    }
    for provider in ["curseforge", "flame"] {
        for (method, params) in [
            ("packs.catalog", json!({"provider":provider,"query":""})),
            (
                "instances.create",
                json!({"provider":provider,"name":"Unavailable","projectId":"1","versionId":"2"}),
            ),
        ] {
            let error = complete(backend.request(method, params)).unwrap_err();
            assert!(
                error.contains("CurseForge is not available in Sheep Launcher yet."),
                "{error}"
            );
        }
    }
    for params in [
        json!({"uid":"../../unknown","version":"1.21.1"}),
        json!({"uid":"net.minecraft","version":"1.21.1"}),
    ] {
        assert!(complete(backend.request("versions.loader", params)).is_err());
    }
    assert_eq!(
        complete(backend.instances()).unwrap().instances.len(),
        loaders.len()
    );
    backend.disconnect();
    companion.verify_stopped();
}

#[test]
fn account_avatars_use_prism_faces() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::{Rgba, RgbaImage};

    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        return;
    };
    let fixture = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    for dir in ["home", "data"] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join(dir))
            .unwrap();
    }
    let skin = |height| {
        let mut image = RgbaImage::new(64, height);
        let red = Rgba([255, 0, 0, 255]);
        image.put_pixel(0, 0, red);
        image.put_pixel(8, 8, red);
        image.put_pixel(9, 8, red);
        image.put_pixel(41, 8, Rgba([0, 0, 255, 128]));
        image.put_pixel(42, 8, Rgba([0, 255, 0, 255]));
        let mut png = io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        STANDARD.encode(png.into_inner())
    };
    let profiles: Vec<_> = [
        skin(64),
        skin(32),
        skin(16),
        STANDARD.encode(b"invalid"),
        String::new(),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, data)| {
        json!({
            "type": "MSA",
            "profile": {
                "id": format!("{:032x}", index + 1),
                "name": format!("Fixture{index}"),
                "skin": {"id": "", "url": "", "variant": "classic", "data": data},
                "capes": []
            },
            "entitlement": {"ownsMinecraft": true, "canPlayMinecraft": true}
        })
    })
    .collect();
    let store = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(root.join("data/accounts.json"))
        .unwrap();
    serde_json::to_writer(store, &json!({"formatVersion": 3, "accounts": profiles})).unwrap();

    let (mut companion, backend, _events) = fixture_backend(Path::new(&executable), &root);
    let listed = complete(backend.accounts("accounts.list", json!({}))).unwrap();
    assert_eq!(listed.accounts.len(), 5);
    for profile in &listed.accounts[..2] {
        assert!(profile.skin_png().is_some());
        let face = profile.face().unwrap();
        let pixels = face.as_bytes(0).unwrap();
        assert_eq!(pixels.len(), 32 * 32 * 4);
        assert_eq!(&pixels[..4], &[0, 0, 255, 255]);
        assert_eq!(&pixels[16..20], &[128, 0, 127, 255]);
        assert_eq!(&pixels[32..36], &[0, 255, 0, 255]);
        assert_eq!(&pixels[48..52], &[0, 0, 0, 0]);
    }
    for profile in &listed.accounts[2..] {
        assert!(profile.face().is_none());
    }
    let mut refreshed = complete(backend.accounts("accounts.list", json!({}))).unwrap();
    let previous = &listed.accounts[0];
    refreshed.accounts[0].reuse_face(previous);
    assert!(Arc::ptr_eq(
        &previous.face().unwrap(),
        &refreshed.accounts[0].face().unwrap()
    ));
    refreshed.accounts[2].reuse_face(previous);
    assert!(refreshed.accounts[2].face().is_none());
    backend.disconnect();
    companion.verify_stopped();
}
