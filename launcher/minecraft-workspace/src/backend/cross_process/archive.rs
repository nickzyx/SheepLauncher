use super::*;

fn zip_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for &(name, data) in entries {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn with_archive_backend(check: impl FnOnce(&Backend, &Path, &Path)) {
    let Some(executable) = env::var_os("SHEEP_TEST_BACKEND") else {
        return;
    };
    let fixture = tempfile::Builder::new()
        .prefix("sheep-archive-")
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
    let path = root.join("pack.zip");
    let instances = root.join("data/instances");
    check(&backend, &path, &instances);
    backend.disconnect();
    companion.verify_stopped();
}

#[test]
fn archive_consent_is_bound_to_one_local_snapshot() {
    with_archive_backend(|backend, path, instances| {
        let config = br#"InstanceType=OneSix
OverrideCommands=true
PreLaunchCommand="$INST_JAVA" -jar packwiz-installer-bootstrap.jar https://packs.example.org/pack.toml
"#;
        let profile =
            br#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1"}]}"#;
        let pack = |contents: &[u8]| {
            zip_entries(&[
                ("wrapper/instance.cfg", config),
                ("wrapper/mmc-pack.json", profile),
                (
                    "wrapper/.minecraft/packwiz-installer-bootstrap.jar",
                    contents,
                ),
            ])
        };
        let bootstrap = zip_entries(&[("fixture", b"original")]);
        let original = pack(&bootstrap);
        fs::write(path, &original).unwrap();
        let mut args =
            json!({"name":"Consent","path":path,"operationId":"import-1","allowBundledMods":false});
        let import = |params: &Value| complete(backend.request("instances.import", params.clone()));
        let prompt = import(&args).unwrap_err();
        let parts: Vec<_> = prompt.splitn(4, ':').collect();
        assert_eq!(parts[0], "PACKWIZ_CONFIRMATION_REQUIRED");
        assert_eq!(parts[1].len(), 64);
        assert_eq!(&parts[2..], ["https", "packs.example.org"]);
        assert!(!instances.join("Consent").exists());
        let operation = json!({"operationId":"import-1"});
        assert_eq!(
            request(backend, "instances.importStatus", operation.clone())["active"],
            false
        );
        assert_eq!(
            request(backend, "instances.cancelImport", operation)["cancelled"],
            false
        );
        args["archiveSha256"] = json!(parts[1]);
        args["packwizConsent"] = json!("trust");
        args["remote"] = json!(true);
        assert!(import(&args).is_err());
        args["remote"] = json!(false);
        args["allowBundledMods"] = json!(true);
        assert!(import(&args).is_err());
        args["allowBundledMods"] = json!(false);
        fs::write(path, pack(&zip_entries(&[("fixture", b"changed")]))).unwrap();
        assert!(import(&args).is_err());
        assert!(!instances.join("Consent").exists());
        fs::write(path, original).unwrap();
        let result = import(&args).unwrap();
        let imported = instances.join(result["id"].as_str().unwrap());
        let settings = fs::read_to_string(imported.join("instance.cfg")).unwrap();
        assert!(settings.contains("OverrideCommands=true"));
        assert!(settings.contains("https://packs.example.org/pack.toml"));
        assert_eq!(
            fs::read(imported.join("minecraft/packwiz-installer-bootstrap.jar")).unwrap(),
            bootstrap
        );
        args["name"] = json!("WithoutSetup");
        args["packwizConsent"] = json!("skip");
        let result = import(&args).unwrap();
        let skipped = instances.join(result["id"].as_str().unwrap());
        assert!(
            !skipped
                .join("minecraft/packwiz-installer-bootstrap.jar")
                .exists()
        );
        assert!(
            !fs::read_to_string(skipped.join("instance.cfg"))
                .unwrap()
                .contains("pack.toml")
        );
    });
}

#[test]
fn reject_conflicting_archive_before_processing() {
    with_archive_backend(|backend, path, instances| {
        fs::write(
            path,
            zip_entries(&[
                ("bin/version.json", b"{}"),
                ("manifest.json", br#"{"manifestType":"minecraftModpack"}"#),
            ]),
        )
        .unwrap();
        let params = json!({"name":"Mixed","path":path});
        let error = complete(backend.request("instances.import", params)).unwrap_err();
        assert!(error.contains("conflicting"));
        assert!(!instances.join("Mixed").exists());
    });
}

#[test]
fn archive_cancel_only_affects_the_active_operation() {
    with_archive_backend(|backend, path, instances| {
        let names: Vec<String> = (0..5000)
            .map(|id| format!("minecraft/config/{id}"))
            .collect();
        let mut entries: Vec<_> = names
            .iter()
            .map(|name| (name.as_str(), b"test".as_slice()))
            .collect();
        entries.push(("instance.cfg", b"InstanceType=OneSix"));
        entries.push((
            "mmc-pack.json",
            br#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1"}]}"#,
        ));
        fs::write(path, zip_entries(&entries)).unwrap();
        let operation = json!({"operationId":"active"});
        let pending = backend
            .queue_request(
                "instances.import",
                json!({"name":"Cancelled","path":path,"operationId":"active"}),
            )
            .unwrap();
        let stale = json!({"operationId":"earlier"});
        assert_eq!(
            request(backend, "instances.cancelImport", stale)["cancelled"],
            false
        );
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let status = request(backend, "instances.importStatus", operation.clone());
            assert!(Instant::now() < deadline && pending.is_empty());
            if status["active"] == true && status["current"].as_u64().is_some_and(|n| n > 0) {
                assert_eq!(status["canCancel"], true);
                assert!(status["current"].as_u64().unwrap() <= status["total"].as_u64().unwrap());
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            request(backend, "instances.cancelImport", operation.clone())["cancelled"],
            true
        );
        assert_eq!(
            complete(pending.recv()).unwrap().unwrap()["cancelled"],
            true
        );
        assert_eq!(
            request(backend, "instances.importStatus", operation)["active"],
            false
        );
        assert!(!instances.join("Cancelled").exists());
        let staging = instances.join(".tmp");
        assert!(!staging.exists() || fs::read_dir(staging).unwrap().next().is_none());
    });
}
