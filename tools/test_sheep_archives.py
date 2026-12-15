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
    assert sorted(preview["files"]) == ["config/a.txt", "config/b.txt"], preview
    for fmt, filename in [("instance", "instance.zip"), ("curseforge", "curse.zip"), ("modrinth", "pack.mrpack")]:
        target = root / filename
        options = dict(format=fmt, version="1.2", references=fmt == "curseforge", selected=["config/a.txt"])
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
        if fmt == "modrinth":
            target = target.rename(root / "renamed.zip")
        rpc("instances.import", path=str(target), name="Imported " + fmt)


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
