# SPDX-License-Identifier: GPL-3.0-only
"""Real vanilla client checks. Only fixed status codes or row indexes leave the guest."""
import subprocess
import time

# Shortcut choices follow the saved account order. Resolve a non-default
# profile inside the guest for secondary-account checks.
PROFILE = r'''
    store=../accounts.json
    test -s "$store" && test ! -L "$store" || exit 51
    i=0
    active=
    other=
    while kind=$(plutil -extract "accounts.$i.type" raw "$store" 2>/dev/null); do
        test "$kind" = MSA || exit 51
        if [[ $(plutil -extract "accounts.$i.active" raw "$store" 2>/dev/null) == true ]]; then
            test -z "$active" || exit 51
            active=$i
        elif [[ -z "$other" ]]; then
            other=$i
        fi
        i=$((i+1))
    done
    test -n "$active" || exit 51
    row=$active
    if [[ "$secondary" == true ]]; then
        test -n "$other" || exit 52
        row=$other
    fi
    profile=$(plutil -extract "accounts.$row.profile.id" raw "$store" | tr A-F a-f)
    player=$(plutil -extract "accounts.$row.profile.name" raw "$store")
    [[ -n "$profile" && -n "$player" ]] || exit 51
    if [[ "$secondary" == true ]]; then
        default_id=$(plutil -extract "accounts.$active.profile.id" raw "$store" | tr A-F a-f)
        test "$profile" != "$default_id" || exit 52
    fi
'''


def profile_settings(secondary):
    return 'secondary=' + ('true' if secondary else 'false') + '\n' + PROFILE


def account_row(ui, base, secondary):
    try:
        return int(ui.shell(base + profile_settings(secondary) + 'echo "$row"'))
    except subprocess.CalledProcessError as exc:
        if exc.returncode == 52:
            raise RuntimeError("Enroll a second Microsoft account in Sheep and keep the original default.") from None
        raise RuntimeError("Could not resolve a saved QA profile inside the guest.") from None


def launch_command(base):
    return base + '''
        cd "$HOME/SheepQA/runtime"
        export DYLD_FRAMEWORK_PATH="$PWD/lib" DYLD_LIBRARY_PATH="$PWD/lib"
        export QT_PLUGIN_PATH="$PWD/plugins" QT_QPA_PLATFORM_PLUGIN_PATH="$PWD/plugins/platforms"
        exec "$script"
    '''


def mark_launch(ui, base):
    # Retain only offsets in the tagged guest instance. Logs never leave Tart.
    ui.shell(base + r'''
        offsets="WoolSource/start-$tag"
        test -f "WoolSource/$tag" && test ! -L "$offsets" || exit 55
        : > "$offsets"
        for report in ../logs/*-0.log; do
            test -f "$report" && test ! -L "$report" || continue
            stat -f '%i %z' "$report" >> "$offsets"
        done
    ''')


def rate_limit(ui, base):
    return ui.shell(base + r'''
        state=
        for report in ../logs/*-0.log; do
            test -f "$report" && test ! -L "$report" || continue
            inode=$(stat -f '%i' "$report")
            offset=$(awk -v id="$inode" '$1==id {print $2}' "WoolSource/start-$tag")
            offset=${offset:-0}
            if test "$(stat -f '%z' "$report")" -lt "$offset"; then offset=0; fi
            next=$(tail -c "+$((offset+1))" "$report" | awk '
                /Request Rate Limited for/ { terminal=1 }
                /Rate Limited!|Retyring Request in|429 Too Many Requests/ { waiting=1 }
                END { if (terminal) print "terminal"; else if (waiting) print "waiting" }')
            if test "$next" = terminal; then state=terminal; break; fi
            if test "$next" = waiting; then state=waiting; fi
        done
        echo "$state"
    ''')


def wait_for(ui, base, condition, failure, timeout, *, starting=False):
    deadline = time.monotonic() + timeout
    limited = False
    while time.monotonic() < deadline:
        if starting and ui.process.poll() is not None:
            raise RuntimeError("The shortcut exited before the Minecraft client started.")
        if ui.shell(base + '\nif test -f "$log" && test ! -L "$log" && ' + condition + '; then echo ready; fi') == "ready":
            return
        if starting:
            state = rate_limit(ui, base)
            if state == "terminal":
                ui.qa_rate_limited = True
                raise RuntimeError("The launcher reported a terminal service rate limit.")
            if state == "waiting" and not limited:
                print("Waiting for launcher-managed backoff", flush=True)
                limited = True
        time.sleep(1)
    if limited:
        ui.qa_rate_limited = True
        raise TimeoutError("No game startup during the launcher-managed retry window.")
    raise TimeoutError(failure)


def check_player(ui, base, secondary):
    # A pinned argument alone doesn't prove which account started Minecraft.
    try:
        ui.shell(base + profile_settings(secondary) + r'''
            test -f "$log" && test ! -L "$log" || exit 53
            awk -v who="$player" '/Setting user: / { seen=($NF==who) } END {exit !seen}' "$log" || exit 54
        ''')
    except subprocess.CalledProcessError as exc:
        if exc.returncode == 54:
            raise AssertionError("The game did not report the expected saved player.") from None
        raise RuntimeError("Unable to check the running player inside the guest.") from None


def create_world(ui):
    # A fresh saves folder goes to Create New World on the first Singleplayer click.
    ui.click("Singleplayer")
    # 1.20.1's pixel font can confuse OCR on the long confirmation label.
    # The World tab is centered and the two bottom buttons are symmetric.
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline:
        words = ui.words() + ui.enlarged_words()
        locations = {label.strip().casefold(): (x, y) for label, x, y in words}
        if all(label in locations for label in ("world", "new world", "cancel")):
            center, tabs_y = locations["world"]
            name_x, name_y = locations["new world"]
            cancel_x, cancel_y = locations["cancel"]
            if (tabs_y < name_y < cancel_y - 100 and 80 < center - name_x < 230
                    and 100 < cancel_x - center < 230):
                ui.screen.mouseMove(2 * center - cancel_x, cancel_y)
                ui.screen.mousePress(1)
                return
        buttons = [(x, y) for label, x, y in words if "create new world" in label.casefold()]
        if buttons and any("new world" in word.casefold() and "create" not in word.casefold() for word, _, _ in words):
            x, y = max(buttons, key=lambda xy: xy[1])
            if any(yy < y - 30 and "new world" in word.casefold() for word, _, yy in words):
                ui.screen.mouseMove(x, y)
                ui.screen.mousePress(1)
                return
        time.sleep(1)
    raise TimeoutError("Could not confirm the new world with the default English name.")


def run_game(ui, app, base, mode):
    # Never reuse a previous launch's evidence, including on the second world run.
    base += r'''
        game=WoolSource/.minecraft
        log="$game/logs/latest.log"
        world="$game/saves/New World"
        test -f "WoolSource/$tag" && test -x "$script" || exit 55
    '''
    ui.shell(base + r'''
        test -x /usr/sbin/lsof
        test ! -L "$game" && test ! -L "$game/logs" && test ! -L "$log" || exit 55
        if [[ -f "$log" ]]; then
            mv "$log" "WoolSource/previous-$tag.log"
        fi
    ''')
    mark_launch(ui, base)
    ui.process = subprocess.Popen([*ui.remote, launch_command(base)],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # A visible title screen and a fresh game log are both required. Allow
    # vanilla dependency downloads on first use of each independent data root.
    wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" && /usr/sbin/lsof -t "$log" 2>/dev/null | grep -q .''',
             "Minecraft did not reach signed-in client startup within ten minutes.", 600, starting=True)
    if mode != "world":
        ui.wait("Singleplayer", timeout=180)
        ui.wait("Quit Game")
    check_player(ui, base, mode == "secondary")
    if mode == "create_world":
        create_world(ui)
    if mode in ("world", "create_world"):
        # A title screen or a generic server-start message alone is insufficient.
        wait_for(ui, base, r'''test -s "$world/level.dat" && grep -q 'joined the game' "$log" &&
            /usr/sbin/lsof -t "$world/session.lock" 2>/dev/null | grep -q .''',
                 "The client did not enter and lock the selected disposable world.", 240)
        # The first joined message can precede the interactive frame. The
        # launcher may also have caused the game to pause on loss of focus.
        for attempt in range(5):
            try:
                ui.click("Save and Quit", timeout=4)
                break
            except TimeoutError:
                if attempt == 4:
                    raise TimeoutError("Could not leave the disposable world via the pause menu.") from None
                ui.key("esc")
        ui.wait("Singleplayer", timeout=90)
        wait_for(ui, base, r'''test -s "$world/level.dat" && ! /usr/sbin/lsof -t "$world/session.lock" >/dev/null 2>&1''',
                 "The synthetic save remained in use after leaving the world.", 30)
    ui.click("Quit Game")
    wait_for(ui, base, r'''grep -q 'Stopping!' "$log" && ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1''',
             "Minecraft did not finish a clean shutdown.", 60)
    ui.stop(app, menu=False)
