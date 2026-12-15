# SPDX-License-Identifier: GPL-3.0-only
"""Signed-in checks for the named offline profile form."""
import uuid

from .launch_account import account_window, stop


def validation(ui, app):
    # Only the synthetic name and the outcome of the guest-side check cross the VM boundary.
    name = "qa" + uuid.uuid4().hex[:14]
    absent = f"name={name}\n" + r"""
        set -eu
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only && test -s accounts.json && test ! -L accounts.json || exit 71
        i=0
        while kind=$(plutil -extract "accounts.$i.type" raw accounts.json 2>/dev/null); do
            if [[ "$kind" == Offline ]]; then
                stored=$(plutil -extract "accounts.$i.profile.name" raw accounts.json)
                test "$stored" != "$name" || exit 72
            fi
            i=$((i+1))
        done
        test "$i" -gt 0
    """
    ui.shell(absent)
    try:
        ax = account_window(ui)
        add = ax.get_by_id("add-offline-account", name="Add Offline Profile")
        field = ax.get_by_id("offline-name", name="Offline player name")
        create = ax.get_by_id("offline-create", name="Create Profile")
        invalid = ax.get_by_id("offline-name-status", name="Use 3–16 letters, numbers or underscores.")
        ready = ax.get_by_id("offline-name-status", name="Your default account will stay the same.")
        add.click()
        field.run("value", value="")
        invalid.wait_until_visible()
        create.expect_disabled()
        ui.type(name[:2])
        field.run("value", value=name[:2])
        create.expect_disabled()
        ui.key("enter")
        field.wait_until_visible()
        ui.type(name[2:3])
        ready.wait_until_visible()
        create.wait_until_actionable()
        ui.key("space")
        invalid.wait_until_visible()
        create.expect_disabled()
        ui.key("esc")
        field.expect_absent()
        add.click()
        field.run("value", value="")
        ui.type(name)
        field.run("value", value=name)
        ready.wait_until_visible()
        create.wait_until_actionable()
        ui.type("x")
        invalid.wait_until_visible()
        create.expect_disabled()
        ui.key("bsp")
        create.wait_until_actionable()
        ax.get_by_id("offline-cancel", name="Cancel").click()
        field.expect_absent()
    finally:
        stop(ui)
    ui.shell(absent)


def profile(ui, app):
    """Explicit opt-in only. Add and remove just the unique synthetic offline profile."""
    from . import verify_profiles
    if app != "sheep" or not getattr(ui, "_default_profile_guard", None):
        raise RuntimeError("A signed-in profile guard is required")
    tag = uuid.uuid4().hex
    name = "qa" + tag[:12]
    base = f"name={name}\ntag={tag}\n" + r'''
        set -euo pipefail
        umask 077
        cd "$HOME/SheepQA"
        test -f .guest-only && test -d runtime && test ! -L runtime || exit 71
        test -s sheep/accounts.json && test ! -L sheep/accounts.json || exit 71
        baseline="runtime/.offline-$tag"
        state() {
            /usr/bin/perl -MJSON::PP -MDigest::SHA=sha256_hex -e '
                my ($name, $tag, $mode) = splice @ARGV, 0, 3;
                local $/;
                my $list = decode_json(<>)->{accounts};
                my @others;
                my $found = 0;
                for my $row (@$list) {
                    if ($row->{profile}{name} eq $name) {
                        die unless $row->{type} eq "Offline" && !$row->{active} && !$found++;
                    } else {
                        push @others, $row->{profile}{id}, $row->{active} ? 1 : 0;
                    }
                }
                die unless @others;
                print sha256_hex(join ":", $tag, @others), "\n";
                die if $mode ne "any" && $mode != $found;
            ' "$name" "$tag" "$1" sheep/accounts.json
        }
        check() {
            test -f "$baseline" && test ! -L "$baseline" || exit 72
            state "$1" | cmp -s - "$baseline"
        }
    '''
    verify_profiles(ui)
    ui.shell(base + '(set -C; state 0 > "$baseline")')
    try:
        ax = account_window(ui)
        ax.get_by_id("add-offline-account").click()
        ax.get_by_id("offline-name").fill(name)
        ax.get_by_id("offline-create").wait_until_actionable()
        ui.key("enter")
        ax.get_by_id("offline-remove").wait_until_actionable()
        ui.shell(base + "check 1")
        verify_profiles(ui)
        stop(ui)
        ax = account_window(ui)
        ax.get_by_role("AXButton", name).click()
        ax.get_by_id("offline-remove").click()
        ax.get_by_id("offline-keep").click()
        ax.get_by_id("offline-remove").wait_until_actionable()
        ax.get_by_id("add-offline-account").click()
        ax.get_by_id("offline-name").fill(name)
        ax.get_by_id("offline-name-status", name="An offline profile with this name already exists.").wait_until_visible()
        ax.get_by_id("offline-create").expect_disabled()
        ax.get_by_id("offline-cancel").click()
        ui.shell(base + "check 1")
    finally:
        stop(ui)
        verify_profiles(ui)
        ui.shell(base + "check any")
        if ui.shell(base + 'if check 0 2>/dev/null; then echo absent; else echo present; fi') == "present":
            ui.shell(base + "check 1")
            try:
                ax = account_window(ui)
                ax.get_by_role("AXButton", name).click()
                ax.get_by_id("offline-remove").click()
                ax.get_by_id("offline-confirm-remove").click()
                ax.get_by_role("AXButton", name).expect_absent()
            finally:
                stop(ui)
        verify_profiles(ui)
        ui.shell(base + 'check 0\nrm -- "$baseline"')
