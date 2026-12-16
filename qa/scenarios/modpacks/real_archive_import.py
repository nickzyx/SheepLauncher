# SPDX-License-Identifier: GPL-3.0-only
"""Opt-in Create Instance checks for public, original archive contents."""
from contextlib import contextmanager
from pathlib import Path
import re
import subprocess
import time
import uuid

from ax import AXError

from ..instance_management.creation_flow import identified
from .archives import cancel, dismiss_launcher_error, name_field, open_import, set_source, submit
from .import_page import COMMANDS_WARNING, guest
from .live_archives import present
from .pack_prompts import MR_TITLE, TRUST_TITLE, approve, default_optional, prompt


SAMPLES = (
    ("curseforge.zip", "curseforge", "curseforge"),
    ("modrinth.zip", "modrinth", "modrinthzip"),
    ("modrinth.mrpack", "modrinth", "modrinthpack"),
    ("modrinth-server.zip", "server", "modrinthserver"),
    ("prism.zip", "instance", "prism"),
    ("multimc.zip", "instance", "multimc"),
    ("polymc.zip", "instance", "polymc"),
    ("technic.zip", "technic", "technic"),
)
PAYLOAD = "/Volumes/My Shared Files/payload/archives"
TRUST_DIALOG = "archive-packwiz-trust-dialog"
INSECURE_WARNING = "archive-packwiz-insecure-warning"
REJECTIONS = {
    "Choose a ZIP containing one Prism or MultiMC instance.": "unrecognized instance layout",
    "The archive has conflicting or missing pack metadata.": "conflicting or missing metadata",
    "The archive contains links, unsupported entries, or too many files.": "unsupported archive entries",
    "The archive contains an invalid file path.": "invalid archive path",
    "The archive contains conflicting file paths.": "conflicting archive paths",
    "This legacy instance type cannot be imported.": "legacy instance type",
    "Instances with custom launcher components cannot be imported.": "custom instance components",
    "Instance archives support standard Minecraft and loader components.": "unsupported instance components",
    "This pack contains bundled mods or downloads outside Modrinth that need review.": "untrusted Modrinth content",
    "Could not open the selected ZIP archive.": "ZIP could not be opened",
}


@contextmanager
def fixtures(ui, app):
    tag = "woolpublic" + uuid.uuid4().hex[:12]
    suffixes = " ".join([*(suffix for _, _, suffix in SAMPLES), "prismskip"])
    base = f'tag={tag}\nshare="{PAYLOAD}"\nsuffixes="{suffixes}"\n' + r'''
        set -euo pipefail
        umask 077
        cd "$HOME/SheepQA/sheep"
        [[ -f ../.guest-only && -f instances/Seed/instance.cfg && ! -L instances ]]
        dir="/tmp/$tag"
        prefs="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        groups=instgroups.json
        snapshot() { find instances -mindepth 1 -maxdepth 1 ! -name .tmp | sort; }
        stages() {
            if [[ -e instances/.tmp ]]; then
                [[ -d instances/.tmp && ! -L instances/.tmp ]] || return 1
                find instances/.tmp -mindepth 1 | sort
            fi
        }
    '''
    guest(ui, base, r'''
        for item in "$dir" instances/"$tag"*; do
            [[ ! -e "$item" && ! -L "$item" ]]
        done
        for item in "$prefs" "$groups"; do
            [[ ! -L "$item" && ( ! -e "$item" || -f "$item" ) ]]
        done
        mkdir "$dir"
        touch "$dir/$tag"
        if [[ -f "$prefs" ]]; then cp -p "$prefs" "$dir/prefs"; fi
        if [[ -f "$groups" ]]; then cp -p "$groups" "$dir/groups"; fi
        snapshot > "$dir/before"
        stages > "$dir/stages-before"
    ''', "Could not reserve disposable public archive fixtures")
    try:
        oracle = Path(__file__).with_suffix(".pl").read_text()
        guest(ui, base, f"""cat > "$dir/compare.pl" <<'PERL'\n{oracle}PERL\n""",
              "Could not prepare the guest archive comparison")
        yield base, tag
    finally:
        stop(ui, app)
        if getattr(ui, "import_launch_fixture", None):
            from .import_launch import LaunchBlocked
            raise LaunchBlocked("Could not confirm shutdown. Preserved the imported fixture.")
        guest(ui, base, r'''
            [[ -d "$dir" && ! -L "$dir" && -f "$dir/$tag" && ! -L "$dir/$tag" ]]
            for suffix in $suffixes; do
                path="instances/$tag$suffix"
                [[ -e "$path" || -L "$path" ]] || continue
                [[ -d "$path" && ! -L "$path" && -f "$path/instance.cfg" && ! -L "$path/instance.cfg" ]]
                grep -Fxq "name=$tag$suffix" "$path/instance.cfg"
                rm -rf -- "$path"
            done
            snapshot | cmp -s - "$dir/before"
            stages | cmp -s - "$dir/stages-before"
            restore() {
                [[ ! -L "$2" ]]
                if [[ -f "$1" ]]; then
                    cp -p "$1" "$2"
                    cmp -s "$1" "$2"
                elif [[ -e "$2" ]]; then
                    [[ -f "$2" ]]
                    rm -- "$2"
                fi
            }
            restore "$dir/prefs" "$prefs"
            restore "$dir/groups" "$groups"
            rm -rf -- "$dir"
            sync
        ''', "Could not confirm public archive fixture cleanup", cleanup=True)


def stop(ui, app):
    if ui.process and ui.process.poll() is None:
        ui.stop(app, menu=False)
    if ui.process and ui.process.returncode:
        raise RuntimeError("Sheep did not quit cleanly; disposable fixture cleanup is unverified.")


def guest_check(ui, command, description):
    try:
        return ui.shell(command, timeout=240)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"{description} (guest status {error.returncode}).") from None
    except subprocess.TimeoutExpired:
        raise TimeoutError(f"{description} timed out.") from None


def inspect_sample(ui, base, filename, kind, name):
    result = guest_check(ui, base + f'''
        file="$share/{filename}"
        if [[ ! -e "$file" && ! -L "$file" ]]; then echo missing; exit; fi
        [[ -s "$file" && -f "$file" && ! -L "$file" ]]
        shasum -a 256 "$file" > "$dir/{name}.sha"
        /usr/bin/perl "$dir/compare.pl" inspect "$file" {kind} {name} none
    ''', "Could not identify and fingerprint the supplied archive")
    if result == "missing":
        return None
    if not re.fullmatch(r"\d+ \d+ (?:none|http|https)", result):
        raise RuntimeError("Invalid public archive inspection result.")
    refs, bundled, packwiz = result.split()
    return int(refs), int(bundled), packwiz


def packwiz_decision(ax, scheme, choice):
    identified(ax.get_by_id(TRUST_DIALOG, name="Trust Packwiz setup?"), "AXWindow")
    dialog = ax.within(TRUST_DIALOG)
    host = "lineofflat.duckdns.org" if scheme == "http" else "raw.githubusercontent.com"
    identified(dialog.get_by_id("archive-packwiz-host", name=f"Pack downloads are configured for {host}."), "AXGroup")
    warning = dialog.get_by_id(INSECURE_WARNING)
    if scheme == "http":
        identified(warning, "AXGroup")
    else:
        warning.expect_absent()
    actions = {
        key: identified(dialog.get_by_id("archive-packwiz-trust-" + key, name=label), "AXButton", press=True)
        for key, label in (("cancel", "Cancel"), ("skip", "Import without setup"), ("confirm", "Trust and Import"))
    }
    actions[choice].click()
    ax.get_by_id(TRUST_DIALOG).expect_absent(30)


def wait_import(ax, form, name, bundled, warning):
    deadline = time.monotonic() + 420
    confirmed = False
    chose_optional = False
    while time.monotonic() < deadline:
        if present(ax.get_by_id(TRUST_DIALOG)):
            raise AssertionError("Archive displayed an unexpected Packwiz prompt.")
        if present(ax.get_by_id("instance/" + name)) or (
            warning and present(ax.get_by_id("launcher-error", name=warning))
        ):
            return None, confirmed
        if present(form.get_by_id("creation-error")):
            for message, reason in REJECTIONS.items():
                if present(form.get_by_id("creation-error", name=message)):
                    return reason, confirmed
            return "unclassified archive rejection", confirmed
        if not chose_optional and present(ax.get_by_id("pack-prompt", name=MR_TITLE)):
            default_optional(ax, "modrinth")
            chose_optional = True
        if not confirmed and present(ax.get_by_id("pack-prompt", name=TRUST_TITLE)):
            if not bundled:
                raise AssertionError("Archive displayed an unexpected Modrinth trust prompt.")
            approve(prompt(ax, TRUST_TITLE))
            confirmed = True
            print("Reviewed the supplied public archive's bundled mods via AX.", flush=True)
        time.sleep(.5)
    raise TimeoutError("No archive import outcome appeared.")


def check_disk(ui, base, filename, kind, name, installed, setup="none"):
    compare = (
        f'/usr/bin/perl "$dir/compare.pl" compare "$share/{filename}" {kind} {name} {setup}'
        if installed else ""
    )
    expected = f'printf "%s\\n" "instances/{name}"' if installed else ':'
    return guest_check(ui, base + f'''
        shasum -a 256 -c "$dir/{name}.sha" >/dev/null
        {{ cat "$dir/case-before"; {expected}; }} | sort | cmp -s - <(snapshot)
        stages | cmp -s - "$dir/stages-before"
        cd instances
        {compare}
    ''', "Original archive, library layout or persisted archive contents differed")


def run_sample(ui, app, base, tag, filename, kind, suffix, *, setup="approved"):
    name = tag + suffix
    metadata = inspect_sample(ui, base, filename, kind, name)
    if metadata is None:
        return "MISSING", "no original archive supplied"
    refs, bundled, packwiz = metadata
    if kind != "instance":
        setup = "none"
    warning = COMMANDS_WARNING if setup == "skipped" else None
    if kind == "curseforge" and refs:
        warning = (
            f"Imported overrides only. {refs} CurseForge files were not downloaded. "
            "Check curseforge-files.json in the instance folder and install required files before playing."
        )
    guest(ui, base, 'snapshot > "$dir/case-before"', "Could not snapshot the guest library")

    result = "FAILED"
    detail = "No archive import outcome appeared."
    installed = False
    try:
        ui.launch(app)
        ax = ui.ax(app)
        form = open_import(ax)
        set_source(form, f"{PAYLOAD}/{filename}")
        suggested = Path(filename).stem
        name_field(form).run("value", value=suggested)
        name_field(form).fill(name)
        submit(form).wait_until_actionable(15).click()
        if kind == "instance":
            expected_scheme = "http" if filename == "polymc.zip" else "https"
            if packwiz != expected_scheme:
                raise AssertionError("The public Packwiz sample had a different URL scheme.")
            if filename == "prism.zip" and setup == "approved":
                packwiz_decision(ax, packwiz, "cancel")
                submit(form).wait_until_actionable(30)
                name_field(form).run("value", value=name)
                check_disk(ui, base, filename, kind, name, installed=False)
                print("Cancel at the Packwiz prompt preserved the source and cleaned staging. Retrying.", flush=True)
                submit(form).click()
            packwiz_decision(ax, packwiz, "confirm" if setup == "approved" else "skip")
        rejection, confirmed = wait_import(ax, form, name, bundled, warning)
        if rejection:
            cancel(ax, form)
            if kind == "server" and rejection == "unrecognized instance layout":
                result, detail = "REJECTED", "publisher server ZIP lacks a client pack index"
            else:
                detail = rejection
        else:
            installed = True
            ax.get_by_id("creation-dialog").expect_absent(30)
            if warning:
                dismiss_launcher_error(ax, warning)
                ax.get_by_id("instance/" + name).wait_until_visible(30)
            if bundled and not confirmed:
                raise AssertionError("Bundled Modrinth content imported without a confirmed warning.")
            if kind == "server":
                raise AssertionError("Server ZIP imported unexpectedly.")
            result = "PASS"
    except AXError:
        detail = "required accessibility control, state or warning was unavailable"
    except (AssertionError, TimeoutError) as error:
        detail = str(error)
    finally:
        stop(ui, app)

    if installed or result == "REJECTED":
        try:
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/Seed").wait_until_visible(60)
            instance = ax.get_by_id("instance/" + name, name=name)
            if installed:
                instance.click(30)
                ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible(30)
            else:
                instance.expect_absent()
        except AXError:
            result, detail = "FAILED", "post-restart library state was unverified"
        finally:
            stop(ui, app)
    comparison = check_disk(ui, base, filename, kind, name, installed and kind != "server", setup)
    if result == "PASS":
        detail = comparison
    return result, detail


def exercise(ui, app):
    results = {}
    with fixtures(ui, app) as (base, tag):
        same = guest(ui, base, r'''
            if [[ -f "$share/modrinth.zip" && ! -L "$share/modrinth.zip" &&
                  -f "$share/modrinth.mrpack" && ! -L "$share/modrinth.mrpack" ]] &&
                cmp -s "$share/modrinth.zip" "$share/modrinth.mrpack"; then
                echo identical
            fi
        ''', "Could not compare the two Modrinth input files")
        if same == "identical":
            print("Modrinth ZIP and MRPACK contain identical bytes; the cases cover two extensions of one pack.", flush=True)
        for filename, kind, suffix in SAMPLES:
            try:
                result, detail = run_sample(ui, app, base, tag, filename, kind, suffix)
            except (AssertionError, TimeoutError) as error:
                result, detail = "FAILED", str(error)
            results[filename] = result
            print(f"{result} {filename}: {detail}", flush=True)
        try:
            result, detail = run_sample(ui, app, base, tag, "prism.zip", "instance", "prismskip", setup="skipped")
        except (AssertionError, TimeoutError) as error:
            result, detail = "FAILED", str(error)
        results["prism-skip"] = result
        print(f"{result} prism.zip without Packwiz setup: {detail}", flush=True)
    if "FAILED" in results.values():
        raise AssertionError("Public archive checks failed; see the per-format outcomes.")
    if "MISSING" in results.values():
        raise RuntimeError("Public archive coverage is incomplete; see the per-format outcomes.")
    if same != "identical":
        raise AssertionError("Expected byte-identical Modrinth ZIP and MRPACK inputs.")
