# SPDX-License-Identifier: GPL-3.0-only
"""Select real ATLauncher pack options with a disposable share-code response."""
from contextlib import contextmanager
import subprocess

from ax import AXError

from .archives import action, checked
from .live_archives import guest, sample, submit_install, wait_done
from .pack_prompts import ATL_TITLE, prompt, row


def recover_share_fixture(ui):
    count = guest(ui, "", r"""
        set -eu
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only
        removed=0
        for dir in /tmp/wool*; do
            key=${dir##*/}
            [[ "$key" =~ ^wool[0-9a-f]{12}$ && -d "$dir" && ! -L "$dir" ]] || continue
            [[ -f "$dir/share-port" && -f "$dir/release-share" ]] || continue
            [[ ! -L "$dir/share-port" && ! -L "$dir/release-share" && ! -s "$dir/release-share" &&
               -f "$dir/$key" && ! -L "$dir/$key" && ! -s "$dir/$key" ]] || exit 81
            port=$(cat "$dir/share-port")
            [[ "$port" =~ ^[1-9][0-9]{3,4}$ ]] && (( port >= 1024 && port <= 65535 )) || exit 82
            if pgrep -x SheepLauncher >/dev/null || pgrep -x sheep-backend >/dev/null; then exit 83; fi
            if /usr/sbin/lsof -t +D "$dir" >/dev/null 2>&1; then exit 84; fi
            if [[ -e "$key" || -L "$key" ]]; then
                [[ -d "$key" && ! -L "$key" && -f "$key/instance.cfg" && ! -L "$key/instance.cfg" ]] || exit 85
                grep -Fxq "name=$key" "$key/instance.cfg" || exit 86
                grep -Fxq 'ManagedPackType=atlauncher' "$key/instance.cfg" &&
                grep -Fxq 'ManagedPackID=Alone' "$key/instance.cfg" &&
                grep -Fxq 'ManagedPackVersionID=1.0.4.3' "$key/instance.cfg" || exit 87
                if /usr/sbin/lsof -t +D "$key" >/dev/null 2>&1; then exit 88; fi
                rm -rf -- "$key"
                [[ ! -e "$key" && ! -L "$key" ]] || exit 89
            fi
            rm -rf -- "$dir"
            [[ ! -e "$dir" && ! -L "$dir" ]] || exit 90
            removed=$((removed + 1))
        done
        printf '%s' "$removed"
    """, "Could not verify and clean a tagged ATLauncher share fixture")
    print(f"QA prior ATLauncher share fixture cleanup count {count}", flush=True)


def show_stage(ax, stage):
    for identifier in ("pack-prompt", "pack-prompt-error", "pack-prompt-status", "pack-prompt-accept",
                       "creation-dialog", "creation-working", "creation-error", "confirm-dialog", "pane/0/library"):
        try:
            state = ",".join(ax.get_by_id(identifier).inspect())
        except AXError as error:
            state = error.reason
        except RuntimeError:
            state = "helper unavailable"
        print(f"ATLauncher {stage} AX {identifier}: {state}", flush=True)


@contextmanager
def share_listener(ui, base):
    server = subprocess.Popen([*ui.remote, base + r"""
        cd "$dir"
        exec /usr/bin/perl -MIO::Socket::INET -e '
            use strict;
            alarm 180;
            my $listener = IO::Socket::INET->new(LocalAddr=>"127.0.0.1",LocalPort=>0,Listen=>1) or die;
            open my $port, ">", "share-port.tmp" or die;
            print $port $listener->sockport;
            close $port or die;
            rename "share-port.tmp", "share-port" or die;
            my $client = $listener->accept or die;
            my $line = <$client>;
            die unless $line =~ m{\AGET /share-codes/sheep-qa HTTP/1\.[01]\r\n\z};
            while (my $header = <$client>) { last if $header eq "\r\n"; }
            for (1..600) { last if -f "release-share"; select undef,undef,undef,.05; }
            die unless -f "release-share";
            my $body = q({"error":false,"code":200,"data":{"pack":"Alone","version":"1.0.4.3","mods":{"optional":[{"name":"Blur","selected":true}]}}});
            print $client "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ",
                length($body), "\r\nConnection: close\r\n\r\n", $body;
            close $client or die;
        '
    """], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        port = guest(ui, base, r"""
            cd "$dir"
            for i in {1..30}; do
                if test -s share-port; then cat share-port; exit 0; fi
                sleep .1
            done
            exit 81
        """, "Wait for the ATLauncher share fixture")
        if not port.isascii() or not port.isdecimal() or not 1024 <= int(port) <= 65535:
            raise AssertionError("The ATLauncher share fixture did not open a valid port")
        yield port, server
    finally:
        if server.poll() is None:
            server.terminate()
            server.wait(timeout=5)


def choose_share(ax, dialog, code, *, cancel=False):
    action(dialog, "pack-prompt-share", "Use Share Code").click()
    share = prompt(ax, "Select a share code", identifier="pack-prompt-share-dialog")
    field = share.get_by_id("pack-prompt-share-code", name="Share code").wait_until_visible()
    if field.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("ATLauncher share code field is missing text input semantics")
    share.get_by_id("pack-prompt-share-submit", name="OK").expect_disabled()
    field.fill(code)
    if cancel:
        action(share, "pack-prompt-share-cancel", "Cancel").click()
    else:
        action(share, "pack-prompt-share-submit", "OK").click()


def exercise(ui, app):
    recover_share_fixture(ui)
    with sample(ui, app, "atlauncher") as (ax, base, key):
        ui.stop(app, menu=False)
        with share_listener(ui, base) as (port, server):
            ui.app = app
            command = f'SHEEP_ATL_SHARE_MOCK_PORT={port} /bin/bash "$HOME/SheepQA/runtime/guest.sh" sheep'
            ui.process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            ax.get_by_id("pane/0/library").wait_until_visible(60)
            base += 'find . -mindepth 1 -maxdepth 1 -type d ! -name .tmp | sort > "$dir/current"\n'
            guest(ui, base, 'cp "$dir/current" "$dir/before"', "Record the library before ATLauncher selection")

            def unchanged():
                guest(ui, base, 'cmp -s "$dir/before" "$dir/current" && test ! -e "$key"',
                      "An unconfirmed or canceled ATLauncher selection changed the library")

            for accept in (False, True):
                creation, confirm = submit_install(ax, key, "atlauncher", "#466", "Alone",
                                                    version_name="1.0.4.3 · 1.12.2  ·  Recommended")
                print("QA ATLauncher submitted the pinned pack version", flush=True)
                try:
                    selection = prompt(ax, ATL_TITLE, 90)
                except RuntimeError:
                    show_stage(ax, "after submission")
                    raise
                print("QA ATLauncher optional controls appeared", flush=True)
                vr = row(selection, 0, "Alone VRPack")
                placeholder = row(selection, 1, "== Optional Mods ==")
                blur = row(selection, 2, "Blur")
                inventory = row(selection, 3, "Inventory Tweaks")
                overlays = row(selection, 4, "MoreOverlays")
                for item in (vr, placeholder, blur, inventory, overlays):
                    checked(item, False)
                if not accept:
                    action(selection, "pack-prompt-cancel", "Cancel").click()
                    ax.get_by_id("pack-prompt").expect_absent()
                    confirm.wait_until_actionable()
                    action(creation, "close-dialog", "Cancel").click()
                    ax.get_by_id("creation-dialog").expect_absent()
                    unchanged()
                    continue

                action(selection, "pack-prompt-recommended", "Select Recommended").click()
                for item in (blur, inventory, overlays):
                    checked(item, True)
                for item in (vr, placeholder):
                    checked(item, False)
                for allow in (False, True):
                    vr.click()
                    warning = prompt(ax, "Warning", identifier="pack-prompt-warning")
                    action(warning, "pack-prompt-warning-yes" if allow else "pack-prompt-warning-no",
                           "Yes" if allow else "No").click()
                    prompt(ax, ATL_TITLE)
                    vr.wait_until_actionable()
                    checked(vr, allow)
                    checked(blur, not allow)
                action(selection, "pack-prompt-none", "Clear All").click()
                vr.wait_until_actionable()
                for item in (vr, placeholder, blur, inventory, overlays):
                    checked(item, False)

                inventory.click()
                checked(inventory, True)
                choose_share(ax, selection, "sheep-qa", cancel=True)
                prompt(ax, ATL_TITLE)
                checked(inventory, True)
                choose_share(ax, selection, "qa/invalid")
                selection.get_by_id("pack-prompt-error", name="Enter a valid ATLauncher share code.").wait_until_visible()
                checked(inventory, True)
                choose_share(ax, selection, "sheep-qa")
                selection.get_by_id("pack-prompt-status", name="Loading share code…").wait_until_visible()
                for identifier in ("pack-prompt-accept", "pack-prompt-share", "pack-prompt-item-2"):
                    selection.get_by_id(identifier).expect_disabled()
                unchanged()
                guest(ui, base, 'touch "$dir/release-share"', "Release the successful synthetic share response")
                if server.wait(timeout=10):
                    raise AssertionError("The share code request did not match the isolated fixture")
                checked(blur, True)
                checked(inventory, False)
                selection.get_by_id("pack-prompt-error").expect_absent()
                print("QA ATLauncher share selection confirmed in AX, accepting installation", flush=True)
                try:
                    action(selection, "pack-prompt-accept", "Install").click()
                    ax.get_by_id("pack-prompt", name=ATL_TITLE).expect_absent(20)
                    print("QA ATLauncher optional dialog closed after acceptance", flush=True)
                    wait_done(ui, ax, "instance/"+key, "creation-error", "ATLauncher selected install", 500,
                              reject_prompt=True)
                except (AssertionError, RuntimeError, TimeoutError):
                    show_stage(ax, "after acceptance")
                    raise
        ui.stop(app, menu=False)
        ui.launch(app)
        ax.get_by_id("instance/"+key, name=key).click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: "+key).wait_until_visible()
        installed = base + r"""
            cd "$key"
            game=minecraft
            if test ! -d "$game" && test -d .minecraft; then game=.minecraft; fi
        """
        for entry in ("ManagedPackType=atlauncher", "ManagedPackID=Alone", "ManagedPackVersionID=1.0.4.3"):
            guest(ui, installed, f"grep -Fxq '{entry}' instance.cfg", f"Missing ATLauncher metadata {entry}")
        guest(ui, installed, "grep -Fq '1.12.2' mmc-pack.json", "Missing Minecraft 1.12.2 component")
        for file, digest in (
            ("Blur-1.0.4-14.jar", "d4647ecb906aab7848565ebb14becf6126ee2e19151b9d41db076608513496b1"),
            ("ChunkAnimator-MC1.12-1.2.jar", "bbaa2013007212b2c23ac63fa7d18ca657b67fceb7fa52f7e648b1152cadc44f"),
        ):
            guest(ui, installed, f'test -f "$game/mods/{file}"', f"Missing persisted {file}")
            guest(ui, installed, f'test "$(shasum -a 256 "$game/mods/{file}" | cut -d\' \' -f1)" = {digest}',
                  f"Wrong SHA-256 for persisted {file}")
        guest(ui, installed, 'test ! -e "$game/VRPack"', "Excluded Alone VRPack was extracted")
        for file in ("Optional Mods.zip", "InventoryTweaks-1.63.jar", "moreoverlays-1.13-mc1.12.1.jar"):
            guest(ui, installed, f'test ! -e "$game/mods/{file}" && test ! -e "$game/mods/{file}.disabled"',
                  f"Excluded {file} was installed")


def dependencies(ui, app):
    with sample(ui, app, "atlauncher") as (ax, base, key):
        base += 'find . -mindepth 1 -maxdepth 1 -type d ! -name .tmp | sort > "$dir/current"\n'
        guest(ui, base, 'cp "$dir/current" "$dir/before"', "Record the library before ATLauncher dependency selection")
        creation, confirm = submit_install(ax, key, "atlauncher", "#414", "Project: Dark Matter",
                                            version_name="1.3.5 · 1.7.10  ·  Recommended")
        selection = prompt(ax, ATL_TITLE, 90)
        ambience = row(selection, 0, "Ambience Resource Pack")
        matmos = row(selection, 4, "MAtmos Sound Mod")
        for item in (ambience, matmos):
            checked(item, False)
        ambience.click()
        for item in (ambience, matmos):
            checked(item, True)
        matmos.click()
        for item in (ambience, matmos):
            item.wait_until_actionable()
            checked(item, False)
        ambience.click()
        for item in (ambience, matmos):
            checked(item, True)
        action(selection, "pack-prompt-cancel", "Cancel").click()
        ax.get_by_id("pack-prompt").expect_absent()
        confirm.wait_until_actionable()
        action(creation, "close-dialog", "Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()
        guest(ui, base, 'cmp -s "$dir/before" "$dir/current" && test ! -e "$key"',
              "Canceled ATLauncher dependency selection changed the library")
