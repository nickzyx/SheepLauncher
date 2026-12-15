# SPDX-License-Identifier: GPL-3.0-only
"""Exercise custom instance creation with controlled signed-in guest fixtures."""
from contextlib import contextmanager
from functools import partial
import hashlib
import json
import shlex
import subprocess
import uuid

from ax import AXError

MINECRAFT = "net.minecraft"
FABRIC = "net.fabricmc.fabric-loader"
FORGE = "net.minecraftforge"
LATEST = "1.21.1"
ALTERNATE = "1.20.1"
OLD = "1.8.9"
FILTERS = (
    ("release", "Releases", ALTERNATE, "Release", "2023-06-12"),
    ("snapshot", "Snapshots", "24w33a", "Snapshot", "2024-08-15"),
    ("old_snapshot", "Old Snapshots", "12w01a", "old_snapshot", "2012-01-05"),
    ("old_beta", "Betas", "b1.7.3", "Old Beta", "2011-07-08"),
    ("old_alpha", "Alphas", "a1.2.6", "Old Alpha", "2010-12-03"),
    ("experiment", "Experiments", "1.19-deep-dark-exp", "Experiment", "2022-02-17"),
)


def release(version, date, kind="release", *, recommended=False, game=None):
    item = dict(version=version, releaseTime=date + "T00:00:00Z", type=kind, recommended=recommended)
    if game:
        item["requires"] = [{"uid": MINECRAFT, "equals": game}]
    return item


def catalog(uid, versions):
    return json.dumps(dict(formatVersion=1, uid=uid, name=uid, versions=versions))


MINECRAFT_CATALOG = catalog(MINECRAFT, [
    release(LATEST, "2024-08-08", recommended=True),
    release(OLD, "2015-12-09"),
    *(release(version, date, kind) for kind, _, version, _, date in FILTERS),
])
FORGE_CHOICES = [
    release("47.3.0", "2024-06-03", recommended=True, game=ALTERNATE),
    release("47.2.0", "2023-09-21", game=ALTERNATE),
    release("52.0.0", "2024-08-09", recommended=True, game=LATEST),
]
FORGE_CATALOG = catalog(FORGE, FORGE_CHOICES)
FABRIC_CATALOG = catalog(FABRIC, [release("0.16.9", "2024-11-01", recommended=True)])


def guest(ui, command, *, cleanup=False):
    try:
        return ui.shell(command)
    except subprocess.CalledProcessError as error:
        failure = RuntimeError if cleanup else AssertionError
        raise failure(f"Creation guest check failed (status {error.returncode}).") from None


@contextmanager
def fixture(ui, app, *, group=False, refresh=False):
    prefix = "WoolCreation" + uuid.uuid4().hex[:12]
    base = f"prefix={prefix}\ngroup_case={int(group)}\nrefresh_case={int(refresh)}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only && test -f instances/Seed/instance.cfg || exit 61
        test ! -L instances && test -f sheeplauncher.cfg && test ! -L sheeplauncher.cfg || exit 62
        guard="../runtime/$prefix"
        settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        test ! -L "$guard" && test ! -L "$settings" && test ! -L meta || exit 63
    '''
    guest(ui, base + r'''
        for path in instances/"$prefix"*; do
            [[ ! -e "$path" && ! -L "$path" ]] || exit 64
        done
        for uid in net.minecraft net.minecraftforge net.fabricmc.fabric-loader; do
            test ! -L "meta/$uid" && test ! -L "meta/$uid/index.json" || exit 65
            [[ ! -e "meta/$uid/index.json" || -f "meta/$uid/index.json" ]] || exit 66
        done
        if [[ "$group_case" == 1 ]]; then
            [[ ! -L instgroups.json && ( ! -e instgroups.json || -f instgroups.json ) ]] || exit 67
        fi
        if [[ "$refresh_case" == 1 ]]; then
            for path in meta/index.json metacache; do
                [[ ! -L "$path" && ( ! -e "$path" || -f "$path" ) ]] || exit 68
            done
        fi
        mkdir "$guard"
        cp -p sheeplauncher.cfg "$guard/config"
        if [[ -f "$settings" ]]; then cp -p "$settings" "$guard/settings"; fi
        if [[ "$group_case" == 1 && -f instgroups.json ]]; then cp -p instgroups.json "$guard/groups"; fi
        if [[ "$refresh_case" == 1 ]]; then
            if [[ -f meta/index.json ]]; then cp -p meta/index.json "$guard/index"; fi
            if [[ -f metacache ]]; then cp -p metacache "$guard/metacache"; fi
        fi
        for uid in net.minecraft net.minecraftforge net.fabricmc.fabric-loader; do
            if [[ -d "meta/$uid" ]]; then touch "$guard/$uid.dir"; fi
            if [[ -f "meta/$uid/index.json" ]]; then cp -p "meta/$uid/index.json" "$guard/$uid.json"; fi
        done
        touch "$guard/prepared"
    ''', cleanup=True)
    try:
        catalogs = ((MINECRAFT, MINECRAFT_CATALOG), (FORGE, FORGE_CATALOG), (FABRIC, FABRIC_CATALOG))
        guest(ui, base + "\n".join(
            f"mkdir -p meta/{uid} && printf '%s\\n' {shlex.quote(data)} > meta/{uid}/index.json"
            for uid, data in catalogs
        ) + r'''

            test "$(head -1 sheeplauncher.cfg)" = '[General]' || exit 69
            sed -Ei '' '/^(AdditionalInstanceDirs|LastUsedInstDirForNewInstance|DownloadGameFilesDuringInstanceCreation|TemplateDir)=/d' sheeplauncher.cfg
            printf 'DownloadGameFilesDuringInstanceCreation=false\n' > "$guard/preferences"
            sed -i '' "1r $guard/preferences" sheeplauncher.cfg
        ''')
        yield base, prefix
    finally:
        if refresh:
            guest(ui, base + 'rm -f -- "$guard/hold"', cleanup=True)
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest(ui, base + r'''
            test -f "$guard/prepared" && test -f "$guard/config" || exit 70
            if [[ -f "$guard/pid" ]]; then
                pid=$(cat "$guard/pid")
                [[ "$pid" =~ ^[0-9]+$ ]] || exit 71
                if kill -0 "$pid" 2>/dev/null; then
                    ps -p "$pid" -o command= | grep -Fq "/usr/bin/perl $guard/server.pl" || exit 72
                    kill "$pid"
                    for attempt in {1..30}; do
                        kill -0 "$pid" 2>/dev/null || break
                        sleep 0.1
                    done
                    ! kill -0 "$pid" 2>/dev/null || exit 73
                fi
            fi
            for path in instances/"$prefix"*; do
                [[ -e "$path" || -L "$path" ]] || continue
                name=${path##*/}
                [[ -d "$path" && ! -L "$path" && -f "$path/instance.cfg" && ! -L "$path/instance.cfg" ]] || exit 74
                grep -Fxq "name=$name" "$path/instance.cfg" || exit 75
                rm -rf -- "$path"
            done
            restore() {
                test ! -L "$2" || exit 76
                if [[ -f "$1" ]]; then
                    cp -p "$1" "$2"
                    cmp -s "$1" "$2"
                else
                    rm -f -- "$2"
                fi
            }
            restore "$guard/config" sheeplauncher.cfg
            restore "$guard/settings" "$settings"
            if [[ "$group_case" == 1 ]]; then restore "$guard/groups" instgroups.json; fi
            if [[ "$refresh_case" == 1 ]]; then
                restore "$guard/index" meta/index.json
                restore "$guard/metacache" metacache
            fi
            for uid in net.minecraft net.minecraftforge net.fabricmc.fabric-loader; do
                test ! -L "meta/$uid" || exit 77
                restore "$guard/$uid.json" "meta/$uid/index.json"
                if [[ ! -e "$guard/$uid.dir" && -d "meta/$uid" ]]; then rmdir "meta/$uid"; fi
            done
            rm -rf -- "$guard"
            sync
        ''', cleanup=True)


def identified(locator, role, *, press=False, timeout=30):
    locator.wait_until_visible(timeout)
    expected = {role, "id"}
    if press:
        expected.add("AXPress")
    if not expected.issubset(locator.inspect()):
        raise AssertionError(f"Expected identified {role} with required actions.")
    return locator


def expect_unchecked(locator):
    try:
        locator.expect_checked(0)
    except AXError as error:
        if error.reason == "unchecked":
            return
        raise
    raise AssertionError("Expected the identified control to be unchecked.")


def launch(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").wait_until_visible(45)
    return ax


def open_form(ax):
    identified(ax.get_by_id("add-instance"), "AXButton", press=True).click()
    identified(ax.get_by_id("creation-dialog", name="Create Instance"), "AXGroup")
    form = ax.within("creation-dialog")
    identified(form.get_by_id("creation-instance-name", name="Instance name"), "AXTextField")
    form.get_by_id("creation-source/custom", name="Custom, selected").wait_until_visible()
    form.get_by_id("creation-root").wait_until_actionable()
    form.get_by_id("creation-loader/none", name="None").expect_checked()
    return form


def close_form(ax, form):
    identified(form.get_by_id("close-dialog", name="Cancel"), "AXButton", press=True).click()
    ax.get_by_id("creation-dialog").expect_absent()
    ax.get_by_id("instance/Seed").wait_until_visible()


def minecraft(form, version, *, label=None):
    form.get_by_id("creation-version-search").fill(version)
    return identified(form.get_by_id(f"minecraft-version/{version}", name=label), "AXRadioButton", press=True)


def choose_minecraft(form, version):
    row = minecraft(form, version)
    row.click()
    row.expect_checked()


def loader(form, uid, label):
    radio = identified(form.get_by_id("creation-loader/" + uid, name=label), "AXRadioButton", press=True)
    radio.click()
    radio.expect_checked()


def submit(form):
    return form.get_by_id("confirm-dialog", name="Create Instance")


def no_instance(ui, base, name):
    guest(ui, base + f'test ! -e instances/{name} && test ! -L instances/{name}')


def verify_instance(ui, base, name, version, *, loader_version=None, group=None):
    expected = [[MINECRAFT, version]]
    if loader_version:
        expected.append([FORGE, loader_version])
    # Use the guest's built-in JavaScript runtime. Return only status codes.
    guest(ui, base + f"item={name}\n" + r'''
        path="instances/$item"
        test -d "$path" && test ! -L "$path" && test -f "$path/instance.cfg" && test ! -L "$path/instance.cfg" || exit 80
        grep -Fxq "name=$item" "$path/instance.cfg" || exit 81
        test -s "$path/mmc-pack.json" && test ! -L "$path/mmc-pack.json" || exit 82
    ''' + f'''/usr/bin/osascript -l JavaScript -e '
        ObjC.import("Foundation");
        const root = ObjC.unwrap($.NSFileManager.defaultManager.currentDirectoryPath);
        const path = root + "/instances/{name}/mmc-pack.json";
        const pack = JSON.parse(ObjC.unwrap($.NSString.stringWithContentsOfFileEncodingError(path, $.NSUTF8StringEncoding, null)));
        const expected = {json.dumps(expected)};
        const actual = pack.components.filter(c => !c.disabled).map(c => [c.uid, c.version]);
        if (pack.formatVersion !== 1 || pack.components.length !== expected.length ||
            actual.length !== expected.length || !expected.every(e => actual.some(a => a[0] === e[0] && a[1] === e[1]))) {{
            throw Error("Unexpected saved Minecraft or loader components");
        }}
    ' ''' + (f'''
        test ! -L instgroups.json && test -s instgroups.json || exit 83
        /usr/bin/plutil -extract groups.{group}.instances json -o - instgroups.json | grep -Fq '"{name}"' || exit 84
    ''' if group else ""))


def apply(ax, form, name):
    identified(submit(form), "AXButton", press=True).click(45)
    ax.get_by_id("creation-dialog").expect_absent(45)
    ax.get_by_id("instance/" + name, name=name).wait_until_visible(45)


def reopen_and_verify(ui, app, base, name, version, *, loader_version=None, group=None):
    ui.stop(app, menu=False)
    ax = launch(ui, app)
    ax.get_by_id("instance/" + name, name=name).wait_until_visible(45)
    verify_instance(ui, base, name, version, loader_version=loader_version, group=group)


def open_and_cancel(ui, app):
    with fixture(ui, app) as (base, prefix):
        ax = launch(ui, app)
        form = open_form(ax)
        form.get_by_id("creation-instance-name").fill(prefix)
        submit(form).wait_until_actionable(30)
        close_form(ax, form)
        no_instance(ui, base, prefix)
        form = open_form(ax)
        form.get_by_id("creation-instance-name").run("value", value=LATEST)
        close_form(ax, form)
        print("Custom creation reopened with a fresh draft, and cancellation left no instance.", flush=True)


def create_vanilla(ui, app, *, from_loader=False, invalid=False):
    with fixture(ui, app) as (base, prefix):
        ax = launch(ui, app)
        form = open_form(ax)
        choose_minecraft(form, ALTERNATE)
        if from_loader:
            loader(form, FORGE, "Forge")
            forge_row(form, 0, "47.3.0, Recommended, 2024-06-03, Release").expect_checked()
            loader(form, "none", "None")
            form.get_by_id("creation-loader-version/0").expect_absent()
            form.get_by_id("creation-loader-status", name="No mod loader is selected.").wait_until_visible()
        name = form.get_by_id("creation-instance-name")
        if invalid:
            name.fill(".")
            submit(form).click(30)
            form.get_by_id("creation-error", name="Choose a valid instance name and group.").wait_until_visible(30)
            name.run("value", value=".")
        name.fill(prefix)
        apply(ax, form, prefix)
        reopen_and_verify(ui, app, base, prefix, ALTERNATE)
        print("Chosen name and Minecraft version persisted with exactly one enabled component.", flush=True)


def default_name(ui, app):
    with fixture(ui, app) as (base, prefix):
        ax = launch(ui, app)
        form = open_form(ax)
        field = form.get_by_id("creation-instance-name")
        field.run("value", value=LATEST)
        choose_minecraft(form, ALTERNATE)
        field.run("value", value=ALTERNATE)
        loader(form, FORGE, "Forge")
        field.run("value", value=ALTERNATE + " Forge")
        field.fill(prefix)
        choose_minecraft(form, LATEST)
        field.run("value", value=prefix)
        loader(form, "none", "None")
        field.run("value", value=prefix)
        field.fill("")
        choose_minecraft(form, ALTERNATE)
        field.run("value", value=ALTERNATE)
        close_form(ax, form)
        no_instance(ui, base, prefix)
        print("Suggestions followed version and loader until edited, then resumed after clearing the name.", flush=True)


def group_choice(ax, form, *, key=None, name):
    identified(form.get_by_id("add-instance-group", name="Group"), "AXButton", press=True).click()
    menu = ax.within("creation-group-choices")
    row = menu.get_by_id("creation-group/" + key, name=name) if key else menu.get_by_role("AXRadioButton", name=name)
    return identified(row, "AXRadioButton", press=True)


def choose_group(ui, app):
    with fixture(ui, app, group=True) as (base, prefix):
        existing, new, canceled = prefix + "ExistingGroup", prefix + "NewGroup", prefix + "CanceledGroup"
        data = json.dumps(dict(formatVersion="1", groups={existing: dict(hidden=False, icon="", instances=["Seed"])}))
        guest(ui, base + f"printf '%s\\n' {shlex.quote(data)} > instgroups.json\ncp instgroups.json \"$guard/seed-groups\"")
        ax = launch(ui, app)
        form = open_form(ax)
        group_choice(ax, form, key="ungrouped", name="Ungrouped").expect_checked()
        submit(form).expect_disabled()
        identified(ax.get_by_id("creation-group/new", name="New Group…"), "AXRadioButton", press=True).click()
        submit(form).expect_disabled()
        form.get_by_id("creation-new-group-name").fill(canceled)
        form.get_by_id("creation-instance-name").fill(prefix + "Canceled")
        close_form(ax, form)
        no_instance(ui, base, prefix + "Canceled")
        guest(ui, base + 'cmp -s instgroups.json "$guard/seed-groups"')

        form = open_form(ax)
        group_choice(ax, form, name=existing).click()
        group_choice(ax, form, name=existing).expect_checked()
        ui.key("esc")
        ax.get_by_id("creation-group-choices").expect_absent()
        existing_item = prefix + "Existing"
        form.get_by_id("creation-instance-name").fill(existing_item)
        apply(ax, form, existing_item)

        form = open_form(ax)
        group_choice(ax, form, key="new", name="New Group…").click()
        submit(form).expect_disabled()
        form.get_by_id("creation-new-group-name").fill(" " + new + " ")
        new_item = prefix + "New"
        form.get_by_id("creation-instance-name").fill(new_item)
        apply(ax, form, new_item)
        reopen_and_verify(ui, app, base, new_item, LATEST, group=new)
        ax.get_by_id("instance/" + existing_item, name=existing_item).wait_until_visible(45)
        verify_instance(ui, base, existing_item, LATEST, group=existing)
        guest(ui, base + f'''
            /usr/bin/plutil -extract groups.{existing}.instances json -o - instgroups.json | grep -Fq '"Seed"'
            if /usr/bin/plutil -extract groups.{canceled} json -o - instgroups.json >/dev/null 2>&1; then exit 85; fi
        ''')
        print("New and existing group membership persisted, and the canceled group was absent.", flush=True)


def filter_minecraft(ui, app):
    with fixture(ui, app):
        ax = launch(ui, app)
        form = open_form(ax)
        form.get_by_id("minecraft-version/" + LATEST).expect_checked()
        releases = identified(form.get_by_id("creation-filter/release", name="Releases"), "AXCheckBox", press=True)
        releases.expect_checked()
        releases.click()
        expect_unchecked(releases)
        form.get_by_id("creation-versions-status", name="No versions match the selected filters.").wait_until_visible()
        submit(form).expect_disabled()
        for kind, label, version, result_type, date in FILTERS[1:]:
            option = identified(form.get_by_id("creation-filter/" + kind, name=label), "AXCheckBox", press=True)
            expect_unchecked(option)
            row = form.get_by_id("minecraft-version/" + version, name=f"{version}, {date}, {result_type}")
            row.expect_absent()
            option.click()
            option.expect_checked()
            row.expect_checked()
            form.get_by_id("minecraft-version/" + LATEST).expect_absent()
            option.click()
            expect_unchecked(option)
            row.expect_absent()
        releases.click()
        releases.expect_checked()
        form.get_by_id("minecraft-version/" + LATEST).expect_checked()
        minecraft(form, ALTERNATE).wait_until_visible()
        form.get_by_id("creation-version-search").fill("no-qa-version-matches")
        form.get_by_id("creation-versions-status", name="No versions match your search.").wait_until_visible()
        form.get_by_id("creation-version-search").fill("")
        form.get_by_id("minecraft-version/" + LATEST).expect_checked()
        close_form(ax, form)
        print("All six type switches controlled the visible rows, and search recovered from no results.", flush=True)


def version_details(ui, app):
    with fixture(ui, app):
        ax = launch(ui, app)
        form = open_form(ax)
        minecraft(form, LATEST, label=f"{LATEST}, Recommended, 2024-08-08, Release").expect_checked()
        row = minecraft(form, ALTERNATE, label=f"{ALTERNATE}, 2023-06-12, Release")
        expect_unchecked(row)
        row.click()
        row.expect_checked()
        form.get_by_id("creation-filter/snapshot").click()
        minecraft(form, "24w33a", label="24w33a, 2024-08-15, Snapshot").wait_until_visible()
        form.get_by_id("creation-version-search").fill("24w33a snapshot")
        form.get_by_id("minecraft-version/24w33a").wait_until_visible()
        close_form(ax, form)
        print("Version rows exposed exact dates, types and the recommendation through Accessibility.", flush=True)


def forge_row(form, index, label):
    return identified(form.get_by_id(f"creation-loader-version/{index}", name=label), "AXRadioButton", press=True)


def choose_family(ui, app):
    with fixture(ui, app) as (base, prefix):
        ax = launch(ui, app)
        form = open_form(ax)
        choose_minecraft(form, ALTERNATE)
        loader(form, FABRIC, "Fabric")
        identified(form.get_by_id("creation-loader-version/0", name="0.16.9, Recommended, 2024-11-01, Release"), "AXRadioButton", press=True).expect_checked()
        loader(form, FORGE, "Forge")
        expect_unchecked(form.get_by_id("creation-loader/" + FABRIC))
        forge_row(form, 0, "47.3.0, Recommended, 2024-06-03, Release").expect_checked()
        choose_minecraft(form, OLD)
        form.get_by_id("creation-loader-status", name="No compatible versions for this Minecraft release.").wait_until_visible(30)
        form.get_by_id("creation-loader-version/0").expect_absent()
        submit(form).expect_disabled()
        loader(form, "none", "None")
        submit(form).wait_until_actionable()
        form.get_by_id("creation-instance-name").fill(prefix)
        close_form(ax, form)
        no_instance(ui, base, prefix)
        print("Loader families switched catalogs, incompatible versions blocked creation, and None restored vanilla.", flush=True)


def choose_loader_version(ui, app):
    with fixture(ui, app) as (base, prefix):
        ax = launch(ui, app)
        form = open_form(ax)
        choose_minecraft(form, ALTERNATE)
        loader(form, FORGE, "Forge")
        recommended = forge_row(form, 0, "47.3.0, Recommended, 2024-06-03, Release")
        recommended.expect_checked()
        chosen = forge_row(form, 1, "47.2.0, 2023-09-21, Release")
        expect_unchecked(chosen)
        form.get_by_id("creation-loader-version/2").expect_absent()
        chosen.click()
        chosen.expect_checked()
        expect_unchecked(recommended)
        form.get_by_id("creation-instance-name").fill(prefix)
        apply(ax, form, prefix)
        reopen_and_verify(ui, app, base, prefix, ALTERNATE, loader_version="47.2.0")
        print("The explicitly selected compatible Forge version survived restart.", flush=True)


# The guest serves only synthetic metadata. Hold the package response until the
# runner has observed loading, then exercise a failed request and retry.
CATALOG_SERVER = r'''
use strict;
use IO::Socket::INET;
use File::Basename qw(dirname);
chdir dirname($0) or die;
my $server = IO::Socket::INET->new(LocalAddr => '127.0.0.1', LocalPort => 0, Proto => 'tcp', Listen => 8) or die;
open my $port, '>', 'port' or die;
print {$port} $server->sockport;
close $port;
$SIG{PIPE} = 'IGNORE';
alarm 240;
while (my $socket = $server->accept()) {
    my $request = <$socket> // '';
    my $file = $request =~ m{^GET /index\.json } ? 'root.json'
             : $request =~ m{^GET /net\.minecraftforge/index\.json } ? 'forge.json'
             : $request =~ m{^GET /net\.minecraft/index\.json } ? 'minecraft.json'
             : '';
    while (defined(my $header = <$socket>)) { last if $header eq "\r\n"; }
    while ($file eq 'forge.json' && -f 'hold') { select undef, undef, undef, 0.1; }
    my ($status, $body) = ('404 Not Found', '');
    if ($file eq 'forge.json' && -f 'fail') {
        $status = '503 Unavailable';
    } elsif ($file ne '' && open(my $data, '<', $file)) {
        local $/;
        ($status, $body) = ('200 OK', <$data>);
        close $data;
    }
    print {$socket} "HTTP/1.1 $status\r\nContent-Type: application/json\r\nContent-Length: " . length($body) . "\r\nConnection: close\r\n\r\n$body";
    close $socket;
}
'''


def refresh_loader_catalog(ui, app):
    with fixture(ui, app, refresh=True) as (base, prefix):
        refreshed = catalog(FORGE, [release("47.4.0", "2024-07-01", game=ALTERNATE), *FORGE_CHOICES])
        index = json.dumps(dict(formatVersion=1, packages=[
            {"uid": uid, "sha256": hashlib.sha256((payload + "\n").encode()).hexdigest()}
            for uid, payload in ((MINECRAFT, MINECRAFT_CATALOG), (FORGE, refreshed))
        ]))
        files = (("server.pl", CATALOG_SERVER), ("root.json", index), ("forge.json", refreshed),
                 ("minecraft.json", MINECRAFT_CATALOG))
        guest(ui, base + "\n".join(
            f"printf '%s\\n' {shlex.quote(content)} > \"$guard/{name}\"" for name, content in files
        ) + r'''

            cp "$guard/root.json" meta/index.json
            nohup /usr/bin/perl "$guard/server.pl" </dev/null >/dev/null 2>&1 &
            echo "$!" > "$guard/pid"
            for attempt in {1..30}; do
                [[ -s "$guard/port" ]] && break
                sleep 0.1
            done
            port=$(cat "$guard/port")
            [[ "$port" =~ ^[0-9]+$ ]] && test "$port" -gt 1024 && test "$port" -lt 65536 || exit 86
            sed -Ei '' '/^MetaURLOverride=/d' sheeplauncher.cfg
            printf 'MetaURLOverride=http://127.0.0.1:%s/\n' "$port" > "$guard/override"
            sed -i '' "1r $guard/override" sheeplauncher.cfg
        ''')
        ax = launch(ui, app)
        form = open_form(ax)
        choose_minecraft(form, ALTERNATE)
        loader(form, FORGE, "Forge")
        draft = form.get_by_id("creation-instance-name")
        draft.fill(prefix)
        label = "47.2.0, 2023-09-21, Release"
        chosen = forge_row(form, 1, label)
        chosen.click()
        chosen.expect_checked()
        print("Selected the nonrecommended Forge release before refreshing.", flush=True)
        refresh = identified(form.get_by_id("refresh-choices", name="Refresh"), "AXButton", press=True)
        guest(ui, base + 'touch "$guard/hold"')
        refresh.click()
        identified(form.get_by_id("creation-loader-status", name="Loading…"), "AXGroup")
        form.get_by_id("refresh-choices", name="Refreshing…").expect_disabled()
        submit(form).expect_disabled()
        form.get_by_id("creation-loader-version/0").expect_absent()
        print("Observed an empty loader list and disabled actions while refreshing.", flush=True)
        guest(ui, base + 'rm -- "$guard/hold"')
        forge_row(form, 0, "47.4.0, 2024-07-01, Release").wait_until_visible(45)
        forge_row(form, 2, label).expect_checked()
        draft.run("value", value=prefix)
        refresh.wait_until_actionable(45)
        print("Observed the new catalog entry and the retained selection and draft.", flush=True)
        guest(ui, base + 'touch "$guard/fail"')
        refresh.click()
        refresh.wait_until_actionable(60)
        identified(form.get_by_id("creation-loader-status"), "AXGroup")
        form.get_by_id("creation-loader-status", name="Loading…").expect_absent()
        form.get_by_id("creation-loader-version/0").expect_absent()
        submit(form).expect_disabled()
        print("The failed refresh exposed an empty list and inhibited creation.", flush=True)
        guest(ui, base + 'rm -- "$guard/fail"')
        refresh.click()
        forge_row(form, 1, "47.3.0, Recommended, 2024-06-03, Release").expect_checked(45)
        draft.run("value", value=prefix)
        submit(form).wait_until_actionable()
        close_form(ax, form)
        no_instance(ui, base, prefix)
        print("Loader refresh exposed loading, preserved the selected version on success, and recovered after failure.", flush=True)


def scenarios(Scenario):
    return tuple(Scenario(identifier, description, action, manages_app=True) for identifier, description, action in (
        ("instance_management.create", "Open and cancel the custom instance form", open_and_cancel),
        ("instance_management.create_vanilla", "Reject an invalid name and save the chosen vanilla instance", partial(create_vanilla, invalid=True)),
        ("instance_management.name_default", "Update the suggested instance name and retain a manual override", default_name),
        ("instance_management.select_creation_group", "Cancel a draft, then create in existing and new groups", choose_group),
        ("mod_loaders.choose_minecraft", "Persist the selected Minecraft release", create_vanilla),
        ("mod_loaders.filter_minecraft", "Filter six Minecraft version types and recover from an empty search", filter_minecraft),
        ("mod_loaders.minecraft_version_details", "Inspect dates, types and recommendations on Minecraft version rows", version_details),
        ("mod_loaders.create_vanilla", "Switch from Forge to None and persist a vanilla profile", partial(create_vanilla, from_loader=True)),
        ("mod_loaders.choose_creation_loader", "Switch loader families and reject an incompatible game version", choose_family),
        ("mod_loaders.choose_creation_loader_version", "Persist an explicitly selected compatible Forge release", choose_loader_version),
        ("mod_loaders.refresh_creation_loader_catalog", "Refresh loader versions and recover from a catalog failure", refresh_loader_catalog),
    ))
