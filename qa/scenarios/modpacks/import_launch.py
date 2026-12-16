# SPDX-License-Identifier: GPL-3.0-only
"""Launch a disposable public import with the saved Sheep account."""

from io import BytesIO
import re
import subprocess
import time

from PIL import Image, ImageStat

from ax import AXError

from ..instance_management.creation_flow import identified
from ..instance_management.shortcut_game import profile_settings


class LaunchBlocked(Exception):
    """Abort the signed-in run when another launch would be unsafe."""


def present(locator):
    try:
        locator.wait_until_visible(0)
    except AXError as error:
        if error.reason not in {"missing", "window", "starting"}:
            raise
        return False
    return True


# Check the original imports before prepare() makes these guest-only changes.
def fixture(name):
    if not re.fullmatch(r"wool[a-z0-9]{12,48}", name):
        raise ValueError("Expected a tagged public import fixture.")
    return f"name={name}\n" + r'''
        set -euo pipefail
        umask 077
        cd "$HOME/SheepQA/sheep/instances"
        [[ -f ../../.guest-only && ! -L ../instances && -d "$name" && ! -L "$name" ]]
        cfg="$name/instance.cfg"
        pack="$name/mmc-pack.json"
        [[ -f "$cfg" && ! -L "$cfg" && -f "$pack" && ! -L "$pack" ]]
        grep -Fxq "name=$name" "$cfg"
        game="$name/minecraft"
        if [[ ! -e "$game" && -d "$name/.minecraft" ]]; then game="$name/.minecraft"; fi
        [[ -d "$game" && ! -L "$game" && ! -L "$game/logs" ]]
        log="$game/logs/latest.log"
        manifest="$game/packwiz.json"
        offsets="$name/.qa-launch-offsets"
        [[ ! -L "$log" && ! -L "$manifest" && ! -L "$offsets" ]]
        boot="$game/packwiz-installer-bootstrap.jar"
        cwd_java() { /usr/sbin/lsof -a -c java -d cwd -t "$game" 2>/dev/null | sort -u || :; }
        config_value() {
            /usr/bin/perl -0777 -ne '
                my @values = /^\Q$ENV{QA_CFG_KEY}\E=([^\r\n]*)\r?$/gim;
                die "duplicate instance setting" if @values > 1;
                if (@values) {
                    my $value = $values[0];
                    $value =~ s/\A"(.*)"\z/$1/s;
                    $value =~ s/\\(["\\])/$1/g;
                    print $value;
                }
            ' "$cfg"
        }
    '''


def guest(ui, base, command, failure):
    try:
        return ui.shell(base + command, timeout=25)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        raise RuntimeError(failure) from None


def prepare(ui, name):
    """Apply local VM runtime settings while Sheep is stopped."""
    result = guest(ui, fixture(name), r'''
        [[ ! -e "$log" && ! -e "$manifest" && -z "$(cwd_java)" ]]
        command=$(QA_CFG_KEY=PreLaunchCommand config_value)
        if [[ -n "$command" ]]; then
            if [[ "$command" == *http://* ]]; then echo insecure; exit; fi
            pattern='^"\$INST_JAVA" -jar packwiz-installer-bootstrap\.jar( -g)? https://raw\.githubusercontent\.com/[^[:space:]]+/pack\.toml$'
            if [[ ! "$command" =~ $pattern ||
                  ! -f "$boot" || -L "$boot" ||
                  "$(shasum -a 256 "$boot" | awk '{print $1}')" != 'a8fbb24dc604278e97f4688e82d3d91a318b98efc08d5dbfcbcbcab6443d116c' ]]; then
                echo unreviewed; exit
            fi
        fi
        for setting in PreLoadCommand PostExitCommand WrapperCommand; do
            value=$(QA_CFG_KEY="$setting" config_value)
            if [[ -n "$value" ]]; then echo unreviewed; exit; fi
        done

        major=$(/usr/bin/perl -MJSON::PP -0777 -ne '
            my ($game) = grep { $_->{uid} eq "net.minecraft" } @{decode_json($_)->{components}};
            my ($minor, $patch) = $game->{version} =~ /\A1\.(\d+)(?:\.(\d+))?\z/;
            print !defined $minor ? 0 : $minor < 17 ? 8 : $minor == 17 ? 16 :
                  $minor < 20 || ($minor == 20 && ($patch // 0) < 5) ? 17 : 21;
        ' "$pack")
        # Avoid the first-run accessibility wizard in the disposable client.
        # Preserve the pack's other options after verifying the original export.
        options="$game/options.txt"
        [[ ! -L "$options" && ( ! -e "$options" || -f "$options" ) ]]
        if [[ -f "$options" ]]; then
            sed -i '' '/^onboardAccessibility:/d' "$options"
        fi
        printf '\nonboardAccessibility:false\n' >> "$options"
        java="$HOME/SheepQA/runtime/java$major/bin/java"
        glfw="$HOME/SheepQA/runtime/qa-software-glfw.dylib"
        # Instance-only settings maintain the normal launch, error and exit surfaces.
        sed -i '' -E '/^(OverrideJavaLocation|JavaPath|AutomaticJava|OverrideNativeWorkarounds|UseNativeGLFW|CustomGLFWPath|OverrideMiscellaneous|CloseAfterLaunch|QuitAfterGameStop|OverrideConsole|ShowConsole|ShowConsoleOnError)=/d' "$cfg"
        if [[ "$major" -ne 0 && -x "$java" && ! -L "$java" ]]; then
            printf 'OverrideJavaLocation=true\nJavaPath=%s\nAutomaticJava=false\n' "$java" >> "$cfg"
        fi
        if [[ -f "$glfw" && ! -L "$glfw" && ( "$major" -eq 0 || "$major" -ge 16 ) ]]; then
            printf 'OverrideNativeWorkarounds=true\nUseNativeGLFW=true\nCustomGLFWPath=%s\n' "$glfw" >> "$cfg"
        fi
        printf '%s\n' OverrideMiscellaneous=true CloseAfterLaunch=false QuitAfterGameStop=false \
            OverrideConsole=true ShowConsole=false ShowConsoleOnError=false >> "$cfg"
        echo ready
    ''', "Could not prepare the imported instance in the VM.")
    if result == "insecure":
        raise RuntimeError("The archive's HTTP Packwiz installer is blocked from the launch check.")
    if result != "ready":
        raise RuntimeError("The imported launch command or Packwiz bootstrap did not pass the fixture review.")


def ensure_stopped(ui, name):
    """Do not remove a fixture still in use by a client or installer."""
    state = guest(ui, fixture(name), r'''
        [[ -x /usr/sbin/lsof ]]
        if [[ -n "$(cwd_java)" ]] ||
           { [[ -f "$log" ]] && /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1; }; then
            echo busy
        else
            echo stopped
        fi
    ''', "Could not check the imported instance before cleanup.")
    if state != "stopped":
        raise LaunchBlocked("An imported Java process is still running. Preserved its fixture.")


def align_fabric(ui, name):
    """Run a separate compatibility check without altering the baseline result."""
    if not name.endswith("multimc"):
        raise AssertionError("Expected the disposable MultiMC instance.")
    guest(ui, fixture(name), r'''
        [[ ! -e "$manifest" && ! -e "$log" && -z "$(cwd_java)" ]]
        /usr/bin/perl -MJSON::PP -0777 -i -pe '
            my $profile = decode_json($_);
            my @loaders = grep { $_->{uid} eq "net.fabricmc.fabric-loader" } @{$profile->{components}};
            die unless @loaders == 1 && $loaders[0]{version} eq "0.16.10";
            $loaders[0]{version} = "0.19.3";
            $_ = encode_json($profile);
        ' "$pack"
    ''', "Could not align Fabric with the published Packwiz version in the disposable import.")
    print("Testing the separate Fabric 0.19.3 override on the verified MultiMC copy.", flush=True)


def check_loader_update(ui, name):
    if not name.endswith("multimc"):
        raise AssertionError("Unexpected installer update.")
    guest(ui, fixture(name), r'''
        [[ -s "$manifest" && -f "$log" ]]
        /usr/bin/perl -MJSON::PP -0777 -ne '
            my %v = map { $_->{uid} => $_->{version} } @{decode_json($_)->{components}};
            die unless $v{"net.minecraft"} eq "1.21.1" && $v{"net.fabricmc.fabric-loader"} eq "0.19.3";
        ' "$pack"
        grep -Fq 'Loading Minecraft 1.21.1 with Fabric Loader 0.19.3' "$log"
    ''', "The persisted profile and first game launch must both use Fabric 0.19.3.")


def mark_launch(ui, base):
    return guest(ui, base, r'''
        [[ ! -e "$log" && -z "$(cwd_java)" ]]
        set -C
        : > "$offsets"
        for report in ../logs/*-0.log; do
            [[ -f "$report" && ! -L "$report" ]] || continue
            stat -f '%i %z' "$report" >> "$offsets"
        done
        if [[ -f "$boot" ]]; then echo packwiz; else echo standard; fi
    ''', "The imported instance did not have a fresh launch state.")


def rate_limit(ui, base):
    result = guest(ui, base, r'''
        state=clear
        for report in ../logs/*-0.log; do
            [[ -f "$report" && ! -L "$report" ]] || continue
            inode=$(stat -f '%i' "$report")
            offset=$(awk -v id="$inode" '$1==id {print $2}' "$offsets")
            offset=${offset:-0}
            if [[ "$(stat -f '%z' "$report")" -lt "$offset" ]]; then offset=0; fi
            next=$(tail -c "+$((offset+1))" "$report" | awk '
                /Request Rate Limited for/ { terminal=1 }
                /Rate Limited!|Retyring Request in|429 Too Many Requests/ { waiting=1 }
                END { if (terminal) print "terminal"; else if (waiting) print "waiting" }')
            if [[ "$next" == terminal ]]; then state=terminal; break; fi
            if [[ "$next" == waiting ]]; then state=waiting; fi
        done
        echo "$state"
    ''', "Could not observe launcher retry status in the VM.")
    if result == "terminal":
        ui.qa_rate_limited = True
        raise LaunchBlocked("The launcher reported a terminal service rate limit.")
    return result == "waiting"


def status(ui, base):
    return guest(ui, base, r'''
        if [[ -f "$log" ]]; then
            owner=$(/usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | sort -u || :)
            if [[ "$owner" =~ ^[0-9]+$ ]] && grep -q 'Setting user: ' "$log"; then
                echo client; exit
            fi
            if [[ -z "$owner" && -z "$(cwd_java)" ]]; then
                if grep -q 'Stopping!' "$log"; then echo stopped
                elif grep -Eqi 'GLFW error (65545|65543)|Failed to find a suitable pixel format|Pixel format not accelerated|Could not create (the )?(OpenGL|display)|Failed to create (the )?(OpenGL|display)' "$log"; then echo graphics
                elif grep -Eqi 'UnsatisfiedLinkError|no lwjgl in java.library.path|incompatible architecture|Failed to load (a )?(native )?library' "$log"; then echo natives
                elif grep -Eqi 'org.lwjgl.LWJGLException|org.lwjgl.opengl.MacOSX|org.lwjgl.opengl.Display.create' "$log"; then echo lwjgl
                elif grep -Eqi 'OutOfMemoryError|insufficient memory' "$log"; then echo memory
                elif grep -Eqi 'UnsupportedClassVersionError|Unsupported class file major version' "$log"; then echo version
                elif grep -Eqi 'MissingModsException|Missing mandatory dependencies|Incompatible mods found|Mod resolution failed' "$log"; then echo mods
                else echo exited; fi
                exit
            fi
        fi
        if [[ -n "$(cwd_java)" ]]; then echo java; else echo pending; fi
    ''', "Could not inspect the isolated game process in the VM.")


def labels(ui):
    try:
        words = ui.words() + ui.enlarged_words()
        # The client can render at a smaller GUI scale after a sidebar resize.
        if not any("quit game" in word.casefold() for word, _, _ in words):
            with Image.open(BytesIO(ui.frame)) as frame:
                width, height = frame.size
            words.extend(ui.enlarged_words((width // 6, height // 4, width * 5 // 6, height * 7 // 8)))
    except (TimeoutError, subprocess.SubprocessError):
        raise RuntimeError("Could not read the guest display for the launch check.") from None
    return [(re.sub(r"^\W+|\W+$", "", word.casefold()), x, y) for word, x, y in words]


def position(words, name):
    return next(((x, y) for word, x, y in words if word == name), None)


def click(ui, point):
    ui.screen.mouseMove(*point)
    time.sleep(.2)
    ui.screen.mousePress(1)


def menu(words):
    quit_button = position(words, "quit game")
    if quit_button and any(position(words, name) for name in ("singleplayer", "single player", "multiplayer")):
        return quit_button
    return None


def custom_title(words):
    # Some modded menus replace the text Quit Game button with an icon.
    single = position(words, "singleplayer") or position(words, "single player")
    multi = position(words, "multiplayer")
    other = position(words, "options") or position(words, "mods")
    return bool(single and multi and other and len({single, multi, other}) == 3)


def launch_error(ui, ax, base):
    if not present(ax.get_by_id("launcher-error")):
        return
    if rate_limit(ui, base):
        ui.qa_rate_limited = True
        raise LaunchBlocked("A service rate limit interrupted the imported game launch.")
    words = " ".join(label for label, _, _ in labels(ui))
    if any(term in words for term in ("signed in again", "account servers", "verify the microsoft account",
                                      "microsoft sign-in", "invalid minecraft session")):
        raise LaunchBlocked("The saved Microsoft session could not launch Minecraft.")
    if "pre-launch command failed" in words:
        raise AssertionError("The imported pre-launch command failed.")
    raise AssertionError("Sheep displayed a launch error before the imported game reached its title screen.")


def wait_menu(ui, ax, base, *, packwiz, update_loader):
    deadline = time.monotonic() + 720
    waiting = False
    handled = set()
    previous = None
    report = time.monotonic() + 45
    while time.monotonic() < deadline:
        if ui.process.poll() is not None:
            raise RuntimeError("Sheep exited during the imported game launch.")
        waiting = rate_limit(ui, base) or waiting
        if present(ax.get_by_id("launch-account-dialog")):
            raise LaunchBlocked("The saved Microsoft default was unavailable at launch.")
        if packwiz and guest(ui, base, r'''
            if [[ -f "$log" ]] && grep -Eqi 'Incompatible mods found|Mod resolution failed' "$log"; then
                echo incompatible
            fi
        ''', "Could not check Fabric loader status.") == "incompatible":
            raise AssertionError("Fabric reported incompatible mods.")
        launch_error(ui, ax, base)
        state = status(ui, base)
        if state != previous:
            print("Imported launch phase " + {
                "pending": "preparing in Sheep",
                "java": "Java started",
                "client": "Minecraft logged its player",
                "stopped": "Minecraft stopped",
                "exited": "Minecraft exited",
                "graphics": "OpenGL initialization failed",
                "natives": "native library load failed",
                "lwjgl": "legacy LWJGL display failure",
                "memory": "Java memory failure",
                "version": "incompatible Java class version",
                "mods": "missing or incompatible mod dependency",
            }[state], flush=True)
            previous = state
        if state == "graphics":
            raise RuntimeError("Tart's OpenGL environment could not start the imported game.")
        if state in {"natives", "lwjgl", "memory", "version", "mods"}:
            raise AssertionError("The client exited during startup. See the classified failure above.")
        if state in {"exited", "stopped"}:
            raise AssertionError("The imported Minecraft process exited before reaching its title screen.")

        # This is the sole native launch confirmation from the backend. Other
        # Continue buttons may belong to the installer or an unrelated window.
        if "memory" not in handled and present(ax.get_by_name("High memory pressure")):
            ax.get_by_role("AXButton", name="Continue").wait_until_actionable(5).click()
            handled.add("memory")
            print("Continued Sheep's high-memory-pressure launch prompt via AX.", flush=True)

        if state == "client" or packwiz:
            words = labels(ui)
            if state == "client" and (menu(words) or custom_title(words)):
                return "versions" in handled
            if time.monotonic() > report:
                text = " ".join(label for label, _, _ in words)
                known = ("singleplayer", "multiplayer", "quit game", "options", "continue", "accessibility",
                         "error", "incompatible", "loading", "failed", "warning", "download", "mods", "packwiz",
                         "updating", "installing", "cancel launch", "minecraft forge", "resource reload",
                         "minecraft", "play", "quit", "single", "multipl", "settings", "server", "world",
                         "proceed", "welcome", "dismiss", "press", "confirm", "agree", "report", "resource",
                         "shader", "render", "opengl", "unsupported", "reload", "menu", "lwjgl", "sodium",
                         "fabulously", "optimization", "language", "telemetry", "privacy", "crash", "graphics")
                markers = [label for label in known if label in text]
                print("Visible startup controls and states", markers or ["no recognized labels"], flush=True)
                with Image.open(BytesIO(ui.frame)) as frame:
                    center = frame.crop((frame.width // 4, frame.height // 4,
                                         frame.width * 3 // 4, frame.height * 3 // 4))
                    values = ImageStat.Stat(center.convert("L"))
                    print("Game center", "uniform" if values.stddev[0] < 4 else "varied",
                          "dark" if values.mean[0] < 10 else "lit", flush=True)
                report = time.monotonic() + 60
            # The launch preflight has already required reviewed HTTPS setup.
            # Only the MultiMC sample has a confirmed loader mismatch.
            if packwiz and state != "client":
                if any(position(words, label) for label in (
                        "continue without installing", "continue without updating", "failed file downloads")):
                    raise AssertionError("Packwiz reported an installation failure.")
                if "versions" not in handled and position(words, "updating multimc versions"):
                    point = position(words, "update" if update_loader else "continue anyways")
                    if point:
                        click(ui, point)
                        handled.add("versions")
                        print("Accepted Packwiz loader update (visual)." if update_loader else
                              "Continued Packwiz without changing the imported versions (visual).", flush=True)
                if "options" not in handled and position(words, "select optional mods"):
                    point = position(words, "ok")
                    if point:
                        click(ui, point)
                        handled.add("options")
                        print("Accepted Packwiz defaults without selecting optional mods (visual).", flush=True)
            if state == "client" and "onboarding" not in handled:
                if any("accessibility onboarding" in word for word, _, _ in words):
                    point = position(words, "continue")
                    if point:
                        click(ui, point)
                        handled.add("onboarding")
                        print("Dismissed Minecraft's accessibility onboarding (visual).", flush=True)
        time.sleep(1)
    if waiting:
        ui.qa_rate_limited = True
        raise LaunchBlocked("No startup during the launcher-managed service retry window.")
    raise AssertionError("The imported game did not reach its title screen within twelve minutes.")


def request_client_quit(ui, base):
    # A restored split or modded menu can lose the visual Quit Game click.
    # Only request normal macOS Quit from the owner of this fresh fixture log.
    guest(ui, base, r'''
        test -f ../../.guest-only && test -f "$log" && test ! -L "$log" || exit 80
        pid=$(/usr/sbin/lsof -a -c java -t "$log" | sort -u)
        [[ "$pid" =~ ^[0-9]+$ ]] || exit 81
        test "$pid" = "$(/usr/sbin/lsof -a -c java -d cwd -t "$(dirname "$(dirname "$log")")" | sort -u)" || exit 82
        test "$pid" = "$(/usr/sbin/lsof -a -c java -t "$log" | sort -u)" || exit 83
        /usr/bin/osascript -l JavaScript - "$pid" <<'JS'
ObjC.import('AppKit')
function run(args) {
    const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(args[0]))
    if (!app || ObjC.unwrap(app.executableURL.lastPathComponent) !== 'java' || !app.terminate)
        throw new Error('The fixture client declined Quit')
}
JS
        for attempt in {1..40}; do
            if ! kill -0 "$pid" 2>/dev/null; then exit 0; fi
            sleep .5
        done
        exit 84
    ''', "Could not confirm graceful macOS Quit of the fixture Java client.")
    print("Verified the fixture client exited after a macOS Quit request.", flush=True)


def stop_control(ax):
    toggle = ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar")
    if present(toggle):
        toggle.click()
    return identified(ax.get_by_id("sidebar-stop", name="Stop Game"), "AXButton", press=True)


def cleanup(ui, ax, base):
    if present(ax.get_by_id("launch-account-dialog")):
        ax.within("launch-account-dialog").get_by_id("launch-account-cancel").click()
        return
    cancel = ax.get_by_id("cancel-launch", name="Cancel Launch")
    if present(cancel):
        cancel.click()
    elif status(ui, base) in {"client", "java"}:
        point = menu(labels(ui))
        if point:
            click(ui, point)
            deadline = time.monotonic() + 12
            while time.monotonic() < deadline and status(ui, base) in {"client", "java"}:
                time.sleep(.5)
        if status(ui, base) in {"client", "java"}:
            stop_control(ax).click()
            ax.within("stop-game-dialog").get_by_id("stop-game-confirm").click()
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        if status(ui, base) not in {"client", "java"} and not present(cancel):
            return
        time.sleep(.5)
    raise LaunchBlocked("Could not confirm cleanup of the imported launch in the VM.")


def launch(ui, app, ax, name, *, require_update=False):
    """Start, observe and quit the selected imported instance in Sheep."""
    if app != "sheep" or not ui.process or ui.process.poll() is not None:
        raise RuntimeError("The signed-in Sheep build must already be open.")
    if getattr(ui, "qa_rate_limited", False):
        raise LaunchBlocked("A previous launch hit a service rate limit.")
    base = fixture(name)
    update_loader = name.endswith("multimc")
    packwiz = mark_launch(ui, base) == "packwiz"
    try:
        ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible()
        button = identified(ax.get_by_id("sidebar-launch", name="Launch"), "AXButton", press=True)
        button.wait_until_actionable().click()
        accepted = wait_menu(ui, ax, base, packwiz=packwiz, update_loader=update_loader)
        if require_update and not accepted:
            raise AssertionError("Did not observe the Packwiz loader update prompt.")

        result = guest(ui, base, profile_settings(False) + r'''
            if awk -v who="$player" '/Setting user: / { seen=($NF==who) } END {exit !seen}' "$log"; then
                echo same
            fi
        ''', "Could not verify the saved Microsoft player inside the VM.")
        if result != "same":
            raise AssertionError("The imported game used a different player.")
        if packwiz and guest(ui, base, r'''
            if [[ -s "$manifest" ]] && /usr/bin/perl -MJSON::PP -0777 -ne '
                my $info = decode_json($_);
                exit !(defined $info->{packFileHash} && defined $info->{indexFileHash});
            ' "$manifest"; then
                echo installed
            fi
        ''', "Could not verify the installed Packwiz manifest in the VM.") != "installed":
            raise AssertionError("Packwiz did not record completed setup in the imported instance.")
        restore_layout = present(ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar"))
        stop_control(ax)
        identified(ax.get_by_id("sidebar-session-status", name="Running"), "AXGroup")
        if restore_layout:
            ax.get_by_id("toggle-instance-sidebar", name="Hide Instance Sidebar").click()
            ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar").wait_until_visible()
        print("Sheep AX running state, one Java process and the signed-in Minecraft title screen verified.", flush=True)

        # Recheck coordinates after opening the launcher sidebar: panes can resize.
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            words = labels(ui)
            point = menu(words)
            if point:
                click(ui, point)
                break
            time.sleep(.5)
        else:
            if not custom_title(words) or status(ui, base) != "client":
                raise AssertionError("The Minecraft title screen could not be verified again for exit.")
            print("Singleplayer, Multiplayer and Options or Mods visible. Using Sheep Stop Game via AX.", flush=True)
            stop_control(ax).click()
            ax.get_by_id("stop-game-dialog",
                         name=f"Force Stop Minecraft? {name}. Unsaved progress and world data may be lost.").wait_until_visible()
            ax.within("stop-game-dialog").get_by_id("stop-game-confirm").click()
        deadline = time.monotonic() + 60
        retry_at = time.monotonic() + 6
        native_quit = False
        while time.monotonic() < deadline:
            state = status(ui, base)
            if state == "stopped":
                break
            # A resizing or unfocused embedded client can miss the first press.
            # Never reuse coordinates or retry outside the verified title menu.
            if point and state == "client" and time.monotonic() >= retry_at:
                if time.monotonic() > deadline - 42:
                    request_client_quit(ui, base)
                    native_quit = True
                    continue
                current = menu(labels(ui))
                if current:
                    print("Title still visible. Pressing the newly located Quit Game button.", flush=True)
                    click(ui, current)
                retry_at = time.monotonic() + 10
            time.sleep(.5)
        else:
            raise AssertionError(f"Minecraft did not record shutdown and release its process ({state}).")
        ax.get_by_id("instance/" + name).wait_until_visible(30)
        ax.get_by_id("sidebar-stop").expect_absent()
        print("Minecraft recorded shutdown and Sheep returned to the library (macOS Quit)." if native_quit else
              "Minecraft quit normally and Sheep returned to the library (visual Quit Game)." if point else
              "Minecraft recorded shutdown and Sheep returned to the library (AX Stop Game).", flush=True)
    except (Exception, KeyboardInterrupt) as error:
        try:
            cleanup(ui, ax, base)
        except (AssertionError, RuntimeError) as cleanup_error:
            raise LaunchBlocked("The imported launch failed and its cleanup could not be confirmed.") from cleanup_error
        if isinstance(error, AXError):
            raise AssertionError("Sheep's required launch control or state was unavailable.") from None
        raise
    finally:
        # Keep the latest frame and any log offsets out of recorded artifacts.
        ui.frame = None
        ui.labels = []
        guest(ui, base, 'rm -- "$offsets"', "Could not remove the launch log offsets from the VM.")
