# SPDX-License-Identifier: GPL-3.0-only
"""Public Modrinth fixtures and AX operations for signed-in resource checks."""
import json
import re
import shlex
import subprocess
from contextlib import contextmanager
from urllib.parse import quote, urlencode

from ax import AXError

from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .world_refresh import guest_check, set_filter, world_file

GAME = "1.20.1"
LEGACY = "1.5.2"
SOURCE = "WoolSource"
FABRIC = "net.fabricmc.fabric-loader"


def public_json(ui, path, **query):
    url = "https://api.modrinth.com/v2/" + path
    if query:
        url += "?" + urlencode(query, quote_via=quote)
    try:
        return json.loads(ui.shell(
            "/usr/bin/curl -fSs --max-time 25 --max-filesize 8000000 -A 'SheepLauncher QA' "
            + shlex.quote(url), timeout=30,
        ))
    except (subprocess.SubprocessError, ValueError):
        raise AssertionError("The public Modrinth fixture catalog could not be read.") from None


def catalog(ui, project, game=GAME, loader=None):
    params = {"game_versions": json.dumps([game]), "include_changelog": "false"}
    if loader:
        params["loaders"] = json.dumps([loader])
    rows = public_json(ui, "project/" + quote(project, safe="") + "/version", **params)
    usable = []
    for version in rows:
        if version.get("version_type") != "release":
            continue
        files = version.get("files", [])
        file = next((item for item in files if item.get("primary")), files[0] if files else None)
        if not file or not file.get("filename", "").lower().endswith((".zip", ".jar", ".litemod")):
            continue
        name = file["filename"]
        digest = file.get("hashes", {}).get("sha512", "")
        url = file.get("url", "")
        if not re.fullmatch(r"[a-f0-9]{128}", digest) or "/" in name or "\\" in name:
            continue
        if not url.startswith("https://cdn.modrinth.com/"):
            continue
        usable.append({
            "project": version["project_id"],
            "id": version["id"],
            "file": name,
            "title": version["name"],
            "sha512": digest,
            "url": url,
            "dependencies": version.get("dependencies", []),
        })
    return usable


def latest(ui, project, game=GAME, loader=None):
    versions = catalog(ui, project, game, loader)
    if not versions:
        raise AssertionError("The public fixture has no compatible downloadable release.")
    return versions[0]


@contextmanager
def content_fixture(ui, app, mode, *, game=GAME, fabric=False, world=False):
    # The OS-open case never uses the copy test's fixed destination.
    with fixture(ui, app, mode, unique=mode == "open_resource_target") as root:
        components = [{"uid": "net.minecraft", "version": game, "important": True}]
        if fabric:
            components.append({"uid": FABRIC, "version": "0.16.10", "cachedName": "Fabric Loader"})
        profile = json.dumps({"formatVersion": 1, "components": components})
        base = root + 'set -o pipefail\ntest -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        seed = base + f"printf '%s\\n' {shlex.quote(profile)} > ../mmc-pack.json\n"
        seed += "mkdir -p texturepacks datapacks\ncp ../mmc-pack.json ../original-profile.json\n"
        if world:
            seed += world_file("Canopy", "QA Canopy") + world_file("Reserve", "QA Reserve")
            seed += "printf 'synthetic-global' > datapacks/probe\ncp -R saves ../original-saves\n"
        guest_check(ui, seed, "Could not prepare the tagged online resource fixture")
        yield base


def open_section(ui, app, section, *, world=False, browse=True):
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-overview").click()
    nav = "Worlds" if world else section
    ax.get_by_id(f"editor-nav-{nav}").click()
    if world:
        row = ax.get_by_role("AXButton", name="QA Canopy").wait_until_visible()
        try:
            row.click(timeout=0)
        except AXError as error:
            if error.reason != "unsupported":
                raise
            ui.click("QA Canopy", exact=True)
            print("Used a visual click for the synthetic world because AXPress was unavailable.", flush=True)
        ax.get_by_id("world-data-packs").click()
    if browse:
        ax.get_by_id("instance-content-browse-downloads").click(30)
    return ax


def search(ui, ax, query, before=""):
    search = ax.get_by_id("download-search", name="Search")
    search.wait_until_actionable(35)
    set_filter(ui, ax.get_by_id("download-search-query"), before, query)
    search.click()


def select_project(ui, ax, query, version, before=""):
    search(ui, ax, query, before)
    ax.get_by_id(f"modrinth-versions/{version['project']}").click(35)
    ax.get_by_id(f"modrinth-install/{version['id']}").wait_until_actionable(35)


def install(ax, version):
    ax.get_by_id(f"modrinth-install/{version['id']}").click()


def exact_file(ui, base, folder, version, *, filename=None):
    file = shlex.quote(f"{folder}/{filename or version['file']}")
    digest = shlex.quote(version["sha512"])
    guest_check(ui, base + f'test -f {file}\ntest ! -L {file}\n'
                + f'test "$(/usr/bin/shasum -a 512 -- {file} | cut -d " " -f1)" = {digest}',
                "The installed file differs from the public fixture checksum")


def expect_absent(ui, base, folder, version):
    file = shlex.quote(f"{folder}/{version['file']}")
    guest_check(ui, base + f"test ! -e {file} && test ! -L {file}",
                "A canceled or unchecked download changed the tagged fixture")


def confirm_prompt(ui, ax, label):
    try:
        ax.get_by_role("AXButton", name=label).click(4)
    except AXError as error:
        if error.reason not in {"missing", "unsupported"}:
            raise
        ui.click(label, exact=True)
        print("Used the native confirmation visually because AXPress was unavailable.", flush=True)
