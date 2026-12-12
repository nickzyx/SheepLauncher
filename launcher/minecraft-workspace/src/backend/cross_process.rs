use std::{
    future::Future,
    pin::pin,
    process::Child,
    task::{Context, Poll, Wake, Waker},
};

use super::*;

const TIMEOUT: Duration = Duration::from_secs(10);

// The RPC futures are woken by the socket reader on its own thread. Waiting
// here keeps this test independent of the GPUI run loop and bounds failures.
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
    log: PathBuf,
}

impl Companion {
    fn connect(&mut self, socket: &Path) -> Backend {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match UnixStream::connect(socket) {
                Ok(stream) => return Backend::connect(stream).unwrap().0,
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
            && let Ok(output) = fs::read_to_string(&self.log)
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
    // A regression that fetches the version cache would only reach loopback.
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
        log,
    };
    let backend = companion.connect(&socket);
    assert_eq!(
        request(&backend, "hello", json!({"version": 1})),
        json!({"version": 1})
    );
    let lock = data.join(".sheep.lock");
    assert!(lock.is_file());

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

    let versions = complete(backend.versions(false)).unwrap();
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
    backend.disconnect();
    companion.verify_stopped();
    assert!(!lock.exists());
    assert!(!data.join("accounts.json").exists());
}

// Exercise the editor against a real companion, without network requests or game launches.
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
