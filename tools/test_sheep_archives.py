"""Local archive smoke test. Pass the path to a built sheep-backend."""
import json
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from zipfile import ZipFile


def exercise(root, stream):
    def rpc(method, expect_error=False, **params):
        request = dict(jsonrpc="2.0", id=1, method=method, params=params)
        stream.write(json.dumps(request).encode() + b"\n")
        while True:
            reply = json.loads(stream.readline())
            if reply.get("id") == 1:
                if expect_error:
                    assert "error" in reply, reply
                    return reply["error"]
                assert "result" in reply, reply
                return reply["result"]

    def game_root(instance_id):
        instances = rpc("instances.list")["instances"]
        return next(Path(item["gameRoot"]) for item in instances if item["id"] == instance_id)

    rpc("hello", version=1)
    source = root / "source.zip"
    refs = [dict(projectID=42, fileID=123, required=True)]
    manifest = dict(manifestType="minecraftModpack", manifestVersion=1, files=refs,
                    overrides="payload", name="Test", version="1", author="Test",
                    minecraft=dict(version="1.20.1", modLoaders=[dict(id="fabric-0.16.0", primary=True)]))
    with ZipFile(source, "w") as archive:
        archive.writestr("manifest.json", json.dumps(manifest))
        archive.writestr("payload/config/a.txt", "included")
        archive.writestr("payload/config/b.txt", "excluded")
        archive.writestr("payload/config/.env", "private")
        archive.writestr("payload/mods/fixture.jar", "synthetic bundled mod")
    error = rpc("instances.import", path=str(source), name="Remote CurseForge", remote=True, expect_error=True)
    assert "only be imported from local archive files" in error["message"], error
    for kind in ["invalid-id", "ambiguous", "traversal", "loader"]:
        bad = root / (kind + ".zip")
        payload = manifest.copy()
        if kind == "invalid-id":
            payload["files"] = [dict(projectID=-1, fileID=123, required=True)]
        if kind == "loader":
            payload["minecraft"] = dict(version="1.20.1", modLoaders=[dict(id="forge-latest")])
        with ZipFile(bad, "w") as archive:
            archive.writestr("manifest.json", json.dumps(payload))
            if kind == "ambiguous":
                archive.writestr("modrinth.index.json", "{}")
            if kind == "traversal":
                archive.writestr("payload/../escape", "invalid")
        rpc("instances.import", path=str(bad), name=kind, expect_error=True)
    result = rpc("instances.import", path=str(source), name="Imported")
    assert "curseforge-files.json" in result.get("warning", ""), result
    instance = result["id"]
    preview = rpc("instances.export", instanceId=instance, preview=True)
    assert sorted(preview["files"]) == ["config/a.txt", "config/b.txt", "mods/fixture.jar"], preview
    missing = game_root(instance) / "config/b.txt"
    missing.unlink()
    target = root / "stale.zip"
    error = rpc("instances.export", instanceId=instance, options={"selected": ["config/a.txt", "config/b.txt"]},
                path=str(target), expect_error=True)
    assert "selected files are no longer available" in error["message"], error
    assert not target.exists()
    assert not list(root.glob(".sheep-export-*"))
    missing.write_text("excluded")
    for fmt, filename in [("instance", "instance.zip"), ("curseforge", "curse.zip"), ("modrinth", "pack.mrpack")]:
        target = root / filename
        selected = ["config/a.txt"]
        if fmt == "modrinth":
            selected.append("mods/fixture.jar")
        options = dict(format=fmt, version="1.2", references=fmt == "curseforge", selected=selected)
        rpc("instances.export", instanceId=instance, options=options, path=str(target))
        rpc("instances.export", instanceId=instance, options=options, path=str(target), expect_error=True)
        with ZipFile(target) as archive:
            prefix = "minecraft" if fmt == "instance" else "overrides"
            assert archive.read(prefix + "/config/a.txt") == b"included"
            assert prefix + "/config/b.txt" not in archive.namelist()
            if fmt == "curseforge":
                index = json.loads(archive.read("manifest.json"))
                assert index["files"] == refs and index["minecraft"] == manifest["minecraft"]
            if fmt == "modrinth":
                index = json.loads(archive.read("modrinth.index.json"))
                assert index["dependencies"] == {"minecraft": "1.20.1", "fabric-loader": "0.16.0"}
                assert archive.read("overrides/mods/fixture.jar") == b"synthetic bundled mod"
        if fmt != "modrinth":
            rpc("instances.import", path=str(target), name="Imported " + fmt, remote=fmt == "instance")
            continue

        target = target.rename(root / "renamed.zip")
        existing = rpc("instances.list")["instances"]
        error = rpc("instances.import", path=str(target), name="Caller without confirmation", expect_error=True)
        assert "bundled mods or downloads" in error["message"], error
        error = rpc("instances.import", path=str(target), name="Unconfirmed mod", allowBundledMods=False, expect_error=True)
        assert error["message"] == "BUNDLED_MODS_CONFIRMATION_REQUIRED", error
        error = rpc("instances.import", path=str(target), name="Remote bundled mod", remote=True, expect_error=True)
        assert "bundled mods or downloads" in error["message"], error
        error = rpc("instances.import", path=str(target), name="Remote with consent", remote=True,
                    allowBundledMods=True, expect_error=True)
        assert "locally selected archive" in error["message"], error
        assert {item["id"] for item in rpc("instances.list")["instances"]} == {item["id"] for item in existing}

        imported = rpc("instances.import", path=str(target), name="Confirmed mod", allowBundledMods=True)
        mod = game_root(imported["id"]) / "mods/fixture.jar"
        assert mod.read_bytes() == b"synthetic bundled mod"

        offsite = root / "offsite.mrpack"
        index["files"] = [
            dict(path="mods/offsite.jar", hashes={"sha512": "0" * 128},
                 downloads=["https://example.invalid/mod.jar"])
        ]
        with ZipFile(offsite, "w") as archive:
            archive.writestr("modrinth.index.json", json.dumps(index))
            archive.writestr("overrides/mods/fixture.jar", b"synthetic bundled mod")
        error = rpc("instances.import", path=str(offsite), name="Outside download", allowBundledMods=True, expect_error=True)
        assert "downloads outside Modrinth" in error["message"], error


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp, socket.socket(socket.AF_UNIX) as sock:
        root = Path(tmp).resolve()
        endpoint = str(root / "rpc")
        process = subprocess.Popen([sys.argv[1], "--socket", endpoint, "--data", str(root / "data")])
        try:
            sock.settimeout(20)
            for _ in range(200):
                if process.poll() is not None or Path(endpoint).exists():
                    break
                time.sleep(0.05)
            sock.connect(endpoint)
            with sock.makefile("rwb", buffering=0) as stream:
                exercise(root, stream)
        finally:
            process.terminate()
            process.wait(timeout=10)
