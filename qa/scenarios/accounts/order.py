# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the authorized Sheep row reorder with two saved profiles."""
from io import BytesIO
import subprocess
import time
import uuid

from . import verify_profiles
from .launch_account import account_window, stop


class RecoveryBlocked(Exception):
    """Abort the entire run if restoration is uncertain."""


def read_state(query):
    # Only retry non-mutating queries. Never repeat a dispatched click or drag.
    try:
        return query()
    except RuntimeError as error:
        if "helper failed or timed out" not in str(error):
            raise
        time.sleep(.5)
        return query()


def snapshot(ui, tag, *, remember=False):
    # The host sees only original/swapped and the integer default index.
    script = f"tag={tag}\nremember={int(remember)}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA"
        test -f .guest-only && test -d runtime && test ! -L runtime || exit 51
        marker=".qa-order-$tag"
        file=sheep/accounts.json
        test -s "$file" && test ! -L "$file" || exit 51
        if plutil -extract accounts.2 json -o /dev/null "$file" 2>/dev/null; then exit 51; fi
        [[ $(plutil -extract sheepDemoSelected raw "$file" 2>/dev/null || true) != true ]] || exit 51
        active=-1
        for i in 0 1; do
            test "$(plutil -extract "accounts.$i.type" raw "$file")" = MSA || exit 51
            id=$(plutil -extract "accounts.$i.profile.id" raw "$file" | tr A-F a-f)
            [[ "$id" =~ ^[0-9a-f]{32}$ ]] || exit 51
            rows[$i]=$(printf '%s:%s' "$tag" "$id" | shasum -a 256 | cut -d' ' -f1)
            if [[ $(plutil -extract "accounts.$i.active" raw "$file" 2>/dev/null || true) = true ]]; then
                test "$active" = -1 || exit 51
                active=$i
            fi
        done
        test "${rows[0]}" != "${rows[1]}" && test "$active" != -1 || exit 51
        if [[ "$remember" = 1 ]]; then
            test "$active" = 0 || exit 51
            for old in .qa-order-*; do
                [[ ! -e "$old" && ! -L "$old" ]] || exit 51
            done
            set -C
            printf '%s %s\n' "${rows[0]}" "${rows[1]}" > "$marker"
            sync
        fi
        test -f "$marker" && test ! -L "$marker" || exit 51
        read -r first second < "$marker"
        if [[ "$first" = "${rows[0]}" && "$second" = "${rows[1]}" ]]; then
            echo "original $active"
        elif [[ "$first" = "${rows[1]}" && "$second" = "${rows[0]}" ]]; then
            echo "swapped $active"
        else
            exit 51
        fi
    '''
    try:
        position, active = ui.shell(script).split()
        if position not in {"original", "swapped"} or active not in {"0", "1"}:
            raise ValueError
        return position, int(active)
    except (ValueError, subprocess.CalledProcessError):
        raise RuntimeError("Cannot safely identify the same two saved Sheep accounts.") from None


def expect(ui, tag, order, ax=None):
    deadline = time.monotonic() + 8
    while True:
        state, active = snapshot(ui, tag)
        if state == order:
            break
        if time.monotonic() >= deadline:
            raise AssertionError("Sheep did not persist the expected saved profile order.")
        time.sleep(.25)
    verify_profiles(ui)
    if ax:
        for index in (0, 1):
            status = "Signed In, Default Account" if index == active else "Signed In"
            read_state(ax.get_by_id(f"account-profile/{index}", name=status).wait_until_actionable)
        read_state(ax.get_by_id("demo-account").wait_until_visible)


def centers(ui):
    # Only fixed UI labels are used. The two 58pt rows and 5pt gaps precede
    # Demo Mode. Require the status of both rows before dispatching input.
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        x, y = ui.wait("Demo Mode", exact=True, leftmost=True, timeout=10)
        rows = [(int(x), int(y + 9 - 63 * (2-i))) for i in range(3)]
        words = ui.labels + ui.enlarged_words()
        if all(any("signed in" in word.casefold().replace("signed ln", "signed in")
                   and abs(xx-x) < 40 and abs(yy-cy-11) < 9 for word, xx, yy in words)
               for _, cy in rows[:2]):
            return rows
        time.sleep(.3)
    raise RuntimeError("Could not verify the two signed-in row positions.")


def point(ui, xy):
    ui.screen.mouseMove(*xy)
    time.sleep(.15)


def option_move(ui, key):
    # Tart's VNC maps Meta to Option and Alt to Command. Verify the actual
    # guest modifier before sending any arrow to the focused profile.
    ui.screen.keyDown("meta")
    try:
        time.sleep(.15)
        if ui.shell("""osascript -l JavaScript -e 'ObjC.import("CoreGraphics");
            (Number($.CGEventSourceFlagsState(0)) & 0x1e0000) === 0x80000 ? "option" : "unexpected"'""") != "option":
            raise RuntimeError("The guest did not receive the Option modifier")
        ui.key(key)
    finally:
        ui.screen.keyUp("meta")
    time.sleep(.5)


def drag(ui, rows, source, destination, *, cancel=False):
    x, y = rows[source]
    end = rows[destination][1]
    point(ui, (x, y))
    ui.screen.mouseDown(1)
    try:
        time.sleep(.2)
        for step in range(1, 17):
            ui.screen.mouseMove(x, round(y + (end - y) * step / 16))
            time.sleep(.045)
        if cancel:
            ui.key("esc")
        time.sleep(.2)
    finally:
        ui.screen.mouseUp(1)
    point(ui, (x, rows[2][1]+90))
    time.sleep(.6)


def background(ui, rows):
    # AccessKit does not expose AXSelected on a Button. Compare the padding
    # of each rendered row against calibrated selected and unselected fills.
    from PIL import Image, ImageStat
    ui.words()
    image = Image.open(BytesIO(ui.frame)).convert("RGB")
    return [ImageStat.Stat(image.crop((x-30, y-25, x+40, y-21))).median for x, y in rows[:2]]


def distance(a, b):
    return sum(abs(x-y) for x, y in zip(a, b))


def check_highlight(ui, rows, index, colors):
    actual = background(ui, rows)
    for i in (0, 1):
        if distance(actual[i], colors[index][i]) >= distance(actual[i], colors[1-index][i]):
            raise AssertionError("The selected profile highlight did not follow its identity.")


def restore(ui, tag, destination):
    stop(ui)
    if snapshot(ui, tag)[0] == "swapped":
        try:
            ax = account_window(ui)
            rows = centers(ui)
            if snapshot(ui, tag)[0] != "swapped":
                raise RuntimeError("The saved order changed unexpectedly during recovery")
            drag(ui, rows, destination, 1-destination)
            expect(ui, tag, "original")
        finally:
            stop(ui)
    expect(ui, tag, "original")
    print("Sheep original account order and default verified after cleanup", flush=True)


def exercise(ui, app, *, direction):
    if app != "sheep" or direction not in ("up", "down") or not getattr(ui, "_default_profile_guard", None):
        raise RuntimeError("Account moves require the signed-in Sheep preflight")
    tag = uuid.uuid4().hex
    source = 1 if direction == "up" else 0
    destination = 1-source
    verify_profiles(ui)
    if snapshot(ui, tag, remember=True) != ("original", 0):
        raise RecoveryBlocked("Original baseline not present before move")
    try:
        ax = account_window(ui)
        expect(ui, tag, "original", ax)
        print("Sheep baseline signed-in rows verified", flush=True)
        rows = centers(ui)
        point(ui, (rows[2][0], rows[2][1]+90))
        colors = {}
        for index in (destination, source):
            ax.get_by_id(f"account-profile/{index}").click()
            time.sleep(.3)
            colors[index] = background(ui, rows)
        if any(distance(colors[0][i], colors[1][i]) < 9 for i in (0, 1)):
            raise RuntimeError("Cannot determine profile selection from the sidebar background.")
        print("Sheep account rows and selection highlights calibrated", flush=True)
        drag(ui, rows, source, 2)
        expect(ui, tag, "original", ax)
        drag(ui, rows, source, destination, cancel=True)
        expect(ui, tag, "original", ax)
        print("Sheep ignored demo target and canceled drag", flush=True)
        point(ui, rows[source])
        ui.screen.mousePress(1)
        point(ui, (rows[2][0], rows[2][1]+90))
        check_highlight(ui, rows, source, colors)
        drag(ui, rows, source, destination)
        read_state(ax.get_by_id("accounts-status", name="Account order saved.").wait_until_visible)
        expect(ui, tag, "swapped", ax)
        check_highlight(ui, rows, destination, colors)
        print("Sheep pointer move retained profile selection and default", flush=True)
        stop(ui)
        expect(ui, tag, "swapped")
        ax = account_window(ui)
        expect(ui, tag, "swapped", ax)
        print("Sheep moved order verified after restart", flush=True)
        rows = centers(ui)
        point(ui, rows[destination])
        ui.screen.mousePress(1)
        point(ui, (rows[2][0], rows[2][1]+90))
        check_highlight(ui, rows, destination, colors)
        ax.get_by_id(f"account-profile/{destination}").focus()
        print("Sheep focused destination with AX", flush=True)
        option_move(ui, direction)
        expect(ui, tag, "swapped", ax)
        read_state(ax.get_by_id("accounts-status", name="Account order saved.").expect_absent)
        print("Sheep keyboard boundary unchanged", flush=True)
        option_move(ui, "down" if direction == "up" else "up")
        expect(ui, tag, "original", ax)
        check_highlight(ui, rows, source, colors)
        print("Sheep keyboard boundary and reverse move verified", flush=True)
        point(ui, rows[source])
        ui.screen.mousePress(1)
        point(ui, (rows[2][0], rows[2][1]+90))
        ax.get_by_id(f"account-profile/{source}").focus()
        option_move(ui, direction)
        expect(ui, tag, "swapped", ax)
        check_highlight(ui, rows, destination, colors)
        print("Sheep focused keyboard move verified", flush=True)
    finally:
        try:
            restore(ui, tag, destination)
        except Exception:
            # A transient AX response can be lost after a completed drop.
            # Never replay the drag. Check the two identities independently.
            try:
                stop(ui)
                expect(ui, tag, "original")
                print("Sheep original order verified despite a lost UI response", flush=True)
            except Exception:
                raise RecoveryBlocked("Original Sheep order or default restoration could not be confirmed. Stop all moves.") from None
        ui.shell(f'''cd "$HOME/SheepQA" && test -f .guest-only && sync &&
                    rm -- .qa-order-{tag} && test ! -e .qa-order-{tag} && sync''')
