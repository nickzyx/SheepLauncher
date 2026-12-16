# SPDX-License-Identifier: GPL-3.0-only
"""Sheep sign-in preflight and manual enrollment in the private VM."""
import subprocess as sp
import time
import uuid
from contextlib import contextmanager


@contextmanager
def preserve_default(ui):
    """Keep a salted default-account comparison entirely inside the guest."""
    if getattr(ui, "_default_profile_guard", None):
        raise RuntimeError("The saved account guard is already active")
    token = uuid.uuid4().hex
    ui._default_profile_guard = token
    try:
        yield
    finally:
        del ui._default_profile_guard
        try:
            ui.shell(f'''set -eu
                cd "$HOME/SheepQA"
                test -f .guest-only && test -d runtime && test ! -L runtime || exit 59
                anchor=runtime/.qa-default-{token}
                if [[ -e "$anchor" || -L "$anchor" ]]; then
                    test -f "$anchor" && test ! -L "$anchor" || exit 59
                    rm -- "$anchor"
                fi
            ''')
        except sp.CalledProcessError:
            raise RuntimeError("Could not remove the saved account comparison inside the guest.") from None


def verify_profiles(ui, apps=("sheep",), *, remember=False):
    # Evaluate only non-secret account metadata in the guest. No names, IDs
    # or authentication material are sent back to the runner.
    if tuple(apps) != ("sheep",):
        raise ValueError("The account check only supports Sheep")
    token = getattr(ui, "_default_profile_guard", "")
    if remember and not token:
        raise ValueError("Use preserve_default to capture a saved account comparison")
    baseline = f'qa_guard={token}\nqa_remember={str(remember).lower()}\n'
    try:
        ui.shell(baseline + r"""
            set -eu
            cd "$HOME/SheepQA/sheep"
            test -f ../.guest-only
            store=accounts.json
            test -s "$store" && test ! -L "$store" || exit 59
            active=
            i=0
            while kind=$(plutil -extract "accounts.$i.type" raw "$store" 2>/dev/null); do
                if [[ "$kind" == MSA && $(plutil -extract "accounts.$i.active" raw "$store" 2>/dev/null) == true ]]; then
                    test -z "$active"
                    active=$(plutil -extract "accounts.$i.profile.id" raw "$store")
                    [[ "$active" =~ ^[a-fA-F0-9]{32}$ ]]
                fi
                i=$((i+1))
            done
            test -n "$active"
            if [[ -n "$qa_guard" ]]; then
                test -d ../runtime && test ! -L ../runtime || exit 59
                anchor="../runtime/.qa-default-$qa_guard"
                digest=$(printf '%s\n%s\n' "$qa_guard" "$active" | tr A-F a-f | shasum -a 256 | awk '{print $1}')
                test "${#digest}" -eq 64
                if [[ "$qa_remember" == true ]]; then
                    umask 077
                    set -C
                    printf '%s\n' "$digest" > "$anchor"
                else
                    test -f "$anchor" && test ! -L "$anchor" || exit 59
                    test "$(cat "$anchor")" = "$digest" || exit 58
                fi
            fi
        """)
    except sp.CalledProcessError as error:
        if error.returncode == 58:
            raise RuntimeError("The original Sheep launcher default changed during the scenario.") from None
        raise RuntimeError("Choose a signed-in Microsoft profile as the default in Sheep. "
                           "Use --enroll sheep if sign-in is required.") from None


def enroll_account(ui, app):
    if app != "sheep":
        raise ValueError("Enrollment only supports Sheep")
    ui.launch(app)
    print("Sign in to Sheep in the Tart window. Restore the original default if you add a second "
          "account, then quit the launcher.", flush=True)
    if ui.process.wait(timeout=900):
        raise RuntimeError("Enrollment window closed unexpectedly")
    verify_profiles(ui, [app])
    print(f"Default Microsoft profile saved in {app}.")


def account_check(ui, signed_in):
    if signed_in:
        from .launch_account import account_window, stop
        ax = account_window(ui)
        try:
            ax.get_by_role("AXButton", "Signed In, Default Account").wait_until_visible(15)
        finally:
            stop(ui)
        print("PASS Sheep account manager with saved sign-in", flush=True)
        return
    ui.launch("sheep")
    from ..workspace import window_controls
    # Move the title bar below the stock guest's notification banner.
    # Measure the actual move because macOS can constrain the window.
    _, top = window_controls(ui)
    ui.screen.mouseMove(860, top)
    ui.screen.mouseDown(1)
    for delta in range(0, 125, 8):
        ui.screen.mouseMove(860, top + delta)
        time.sleep(.04)
    ui.screen.mouseUp(1)
    time.sleep(.4)
    _, top = window_controls(ui)
    # The account avatar is the middle of the three top-right toolbar controls.
    ui.screen.mouseMove(1140, top)
    time.sleep(.4)
    ui.screen.mousePress(1)
    ui.click("Manage Accounts")
    ui.wait("Demo Mode")
    ui.shell('test ! -s "$HOME/SheepQA/sheep/accounts.json"')
    ui.stop("sheep")
    print("PASS Sheep account manager (offline UI only)")


def exercise(ui):
    account_check(ui, signed_in=True)
    verify_profiles(ui)
