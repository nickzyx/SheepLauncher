# SPDX-License-Identifier: GPL-3.0-only
"""Explicit game checks, separate from inspection-only archive scenarios."""
from functools import partial

from . import live_archives, platform_archives, real_archive_import as public


# Only launch reviewed local inputs. A successful import alone conveys no trust.
REVIEWED = {
    "curseforge.zip": "a6debd91cbf64388d4582fe6299951d77927052ba982585e8b1ed5c771e6e12d",
    "modrinth.mrpack": "6c64fbbbc0f57796dfdd6afb203963895cc5940a488b833ca0618ad4bba1b962",
    "modrinth.zip": "6c64fbbbc0f57796dfdd6afb203963895cc5940a488b833ca0618ad4bba1b962",
    "multimc.zip": "ffac456c7bd3954ed302a12ffab8fd2c56ea4b4cb4c33e76c7efb36db4953538",
    "polymc.zip": "5d235e7ea1ad43ac2aaf125c1e5892d02b60c39b6ea0d2e787db4cd7e252be9b",
    "prism.zip": "d95a888de6abc69a47d8f5df13e4241e06960875f52d39b4f1b1bb031b165ec7",
    "technic.zip": "0758d75cf4e447ee296c9e563258160363d322e792820aad32b766bc581c217c",
}


def start(ui, app, name, *, require_update):
    from . import import_launch
    import_launch.prepare(ui, name)
    ui.import_launch_fixture = name
    ui.launch(app)
    try:
        ax = ui.ax(app)
        ax.get_by_id("instance/" + name, name=name).click(60)
        ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible()
        import_launch.launch(ui, app, ax, name, require_update=require_update)
    finally:
        public.stop(ui, app)
        import_launch.ensure_stopped(ui, name)
        ui.import_launch_fixture = None
    if name.endswith("multimc"):
        import_launch.check_loader_update(ui, name)


def local(ui, app, *, sample, skip, current_fabric=False):
    filename, kind, suffix = sample
    with public.fixtures(ui, app) as (base, tag):
        expected = REVIEWED[filename]
        public.guest_check(ui, base + f'''
            test ! -L "$share/{filename}"
            test "$(shasum -a 256 "$share/{filename}" | cut -d" " -f1)" = "{expected}"
        ''', "Unreviewed or missing public launch archive")
        result, detail = public.run_sample(ui, app, base, tag, filename, kind, suffix,
                                          setup="skipped" if skip else "approved")
        if result != "PASS":
            raise AssertionError("Import before launch failed. " + detail)
        print("Verified imported files and settings after restart.", flush=True)
        if skip:
            print("Launching bundled files only, with Packwiz omitted.", flush=True)
        if current_fabric:
            from . import import_launch
            import_launch.align_fabric(ui, tag + suffix)
        start(ui, app, tag + suffix, require_update=suffix == "multimc" and not current_fabric)


def cases(scenario):
    for sample in public.SAMPLES:
        filename, kind, suffix = sample
        if kind == "server":
            continue
        for skip in ((False, True) if suffix == "prism" else (suffix == "polymc",)):
            key = suffix + ("skip" if skip and suffix == "prism" else "")
            yield scenario("modpacks.launch_import_" + key,
                           "Launch " + filename + (" without Packwiz" if skip else "") + " after import and restart",
                           partial(local, sample=sample, skip=skip), manages_app=True, game=True)
        if suffix == "multimc":
            yield scenario("modpacks.launch_import_multimc_current_fabric",
                           "Launch a fresh MultiMC import with the current Packwiz Fabric version applied separately",
                           partial(local, sample=sample, skip=False, current_fabric=True), manages_app=True, game=True)
    yield scenario("modpacks.launch_import_https", "Launch the direct HTTPS Modrinth import after restart",
                   partial(platform_archives.direct, after_import=start), manages_app=True, game=True)
    for provider in live_archives.CANDIDATES:
        yield scenario("modpacks.launch_reimport_" + provider, "Launch the " + provider + " ZIP copy after reimport",
                       partial(live_archives.exercise, provider=provider, after_import=start), manages_app=True, game=True)
