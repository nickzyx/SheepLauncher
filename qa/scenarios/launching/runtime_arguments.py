# SPDX-License-Identifier: GPL-3.0-only
"""Check Prism-compatible launch arguments without running a game or retaining raw argv."""
import shlex
import time

from .stop import preserve_workspace
from ..launcher_settings.network_settings import stop
from ..instance_content.world_refresh import guest_check


WRAPPER = r'''
set -eu
cd "$1"
shift
test -f "$2"
shift 2
{
    for arg do
        case "$arg" in
            "-Dorg.lwjgl.glfw.libname=$PWD/qa-glfw.dylib") printf '%s\n' glfw ;;
            "-Dorg.lwjgl.openal.libname=$PWD/qa-openal.dylib") printf '%s\n' openal ;;
            "-Dorg.lwjgl.sdl.libname=$PWD/qa-sdl.dylib") printf '%s\n' sdl ;;
            java.base/java.net=ALL-UNNAMED) printf '%s\n' legacy-services ;;
        esac
    done
    if test "${QA_RUNTIME_ENV-}" = 'qa launch value'; then printf '%s\n' environment; fi
} > runtime-markers.next
mv runtime-markers.next runtime-markers
# Do not read the launch script from stdin or invoke Java.
exit 71
'''


def run_probe(ui, app, base, expected):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").click(45)
    ax.get_by_id("sidebar-launch", name="Launch").click()
    deadline = time.monotonic() + 160
    while time.monotonic() < deadline:
        if ui.shell(base + 'if test -f WoolSource/runtime-markers; then printf ready; fi') == "ready":
            break
        time.sleep(1)
    else:
        checkpoint = ui.shell(base + """
            if test -f WoolSource/runtime-invoked; then printf invoked; fi
        """)
        if checkpoint == "invoked":
            raise AssertionError("The synthetic wrapper started but did not reach the marker capture.")
        raise TimeoutError("The launcher did not invoke the synthetic wrapper.")
    stop(ui, app)
    lines = "".join(marker + "\n" for marker in sorted(expected))
    guest_check(ui, base + f"""
        LC_ALL=C sort WoolSource/runtime-markers > WoolSource/runtime-actual
        printf '%b' {shlex.quote(lines)} | cmp -s WoolSource/runtime-actual -
        test ! -e WoolSource/.minecraft/logs/latest.log
    """, "The synthetic JVM argument or environment markers differed")


def fixture(ui, base):
    guest_check(ui, base + f"""
        cat > WoolSource/qa-wrapper-body.sh <<'WRAPPER'
{WRAPPER}
WRAPPER
        {{
            printf 'touch "%s/runtime-invoked"\\n' "$PWD/WoolSource"
            cat WoolSource/qa-wrapper-body.sh
        }} > WoolSource/qa-wrapper.sh
        for library in glfw openal sdl; do touch "WoolSource/qa-$library.dylib"; done
    """, "Could not create the tagged argument fixture")
    guest_check(ui, base + r'''
        cfg=WoolSource/instance.cfg
        sed -E -i '' '/^(OverrideConsole|ShowConsole|ShowConsoleOnError|OverrideNativeWorkarounds|UseNativeGLFW|CustomGLFWPath|ConfigVersion)=/d' "$cfg"
        printf '%s\n' 'ConfigVersion=1.3' 'OverrideConsole=true' 'ShowConsole=false' 'ShowConsoleOnError=false' 'OverrideCommands=true' >> "$cfg"
        case "$PWD" in *[!A-Za-z0-9_./-]*) exit 69 ;; esac
        printf 'WrapperCommand=/bin/sh %s %s -- %s\n' "$PWD/WoolSource/qa-wrapper.sh" "$PWD/WoolSource" "$tag" >> "$cfg"
    ''', "Could not configure the synthetic wrapper")


def native_and_environment(ui, app):
    with preserve_workspace(ui, app) as base:
        fixture(ui, base)
        guest_check(ui, base + r'''
            cfg=WoolSource/instance.cfg
            printf '%s\n' 'OverrideNativeWorkarounds=true' 'UseNativeGLFW=true' 'UseNativeOpenAL=true' 'UseNativeSDL=true' 'OverrideEnv=true' \
                'Env="{\"QA_RUNTIME_ENV\":\"qa launch value\"}"' >> "$cfg"
            for library in GLFW OpenAL SDL; do
                lower=$(printf %s "$library" | tr '[:upper:]' '[:lower:]')
                printf 'Custom%sPath=%s/WoolSource/qa-%s.dylib\n' "$library" "$PWD" "$lower" >> "$cfg"
            done
        ''', "Could not set the synthetic native paths and environment")
        run_probe(ui, app, base, {"glfw", "openal", "sdl", "environment"})
        guest_check(ui, base + r'''
            rm -- WoolSource/runtime-markers WoolSource/runtime-invoked WoolSource/qa-sdl.dylib
            sed -E -i '' 's/^UseNativeGLFW=true$/UseNativeGLFW=false/; s/^Env=.*/Env={}/' WoolSource/instance.cfg
        ''', "Could not prepare disabled and missing native library cases")
        run_probe(ui, app, base, {"openal"})
        print("Wrapper received only enabled existing native paths and the selected environment value.", flush=True)


def legacy(ui, app):
    with preserve_workspace(ui, app) as base:
        fixture(ui, base)
        guest_check(ui, base + r'''
            printf '%s\n' 'OverrideNativeWorkarounds=true' 'UseNativeGLFW=false' 'UseNativeOpenAL=false' 'UseNativeSDL=false' \
                'OverrideLegacySettings=true' 'OnlineFixes=true' 'OverrideEnv=true' 'Env={}' >> WoolSource/instance.cfg
        ''', "Could not set the synthetic legacy override")
        run_probe(ui, app, base, set())
        guest_check(ui, base + r'''
            rm -- WoolSource/runtime-markers WoolSource/runtime-invoked
            mkdir WoolSource/patches
            printf '%s\n' '{"formatVersion":1,"uid":"qa.runtime.legacy","name":"Synthetic legacy services trait","version":"1","+traits":["legacyServices"]}' > WoolSource/patches/qa.runtime.legacy.json
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.1","important":true},{"uid":"qa.runtime.legacy","version":"1"}]}' > WoolSource/mmc-pack.json
        ''', "Could not add the synthetic legacy services trait")
        run_probe(ui, app, base, {"legacy-services"})
        guest_check(ui, base + r'''
            rm -- WoolSource/runtime-markers WoolSource/runtime-invoked
            sed -i '' 's/^OnlineFixes=true$/OnlineFixes=false/' WoolSource/instance.cfg
        ''', "Could not disable the synthetic legacy override")
        run_probe(ui, app, base, set())
        print("Only the enabled legacy-services profile received the modular Java network access flag.", flush=True)


SDL_PROBE = r'''
import java.nio.file.Path;

class SdlProbe {
    public static void main(String[] args) throws Exception {
        Path expected = Path.of(args[0]).toRealPath();
        String configured = System.getProperty("org.lwjgl.sdl.libname");
        if (configured == null || !Path.of(configured).toRealPath().equals(expected))
            throw new IllegalStateException("Wrong SDL path");
        System.load(configured);
        Process check = new ProcessBuilder("/usr/sbin/lsof", "-a", "-p",
            Long.toString(ProcessHandle.current().pid()), "-d", "txt", "-Fn", expected.toString())
            .redirectError(ProcessBuilder.Redirect.DISCARD).start();
        String mappings = new String(check.getInputStream().readAllBytes(), java.nio.charset.StandardCharsets.UTF_8);
        if (check.waitFor() != 0 || mappings.lines().noneMatch(line -> line.equals("n" + expected)))
            throw new IllegalStateException("Configured SDL file was not mapped");
        Path.of("runtime-markers").toFile().createNewFile();
    }
}
'''


def load_sdl(ui, app):
    with preserve_workspace(ui, app) as base:
        guest_check(ui, base + f'''
            test -f "WoolSource/$tag" && test ! -L WoolSource
            test -f "$HOME/SheepQA/runtime/qa-sdl.dylib" && test ! -L "$HOME/SheepQA/runtime/qa-sdl.dylib"
            cp "$HOME/SheepQA/runtime/qa-sdl.dylib" WoolSource/qa-sdl.dylib
            cat > WoolSource/SdlProbe.java <<'JAVA'
{SDL_PROBE}
JAVA
            cat > WoolSource/qa-sdl-wrapper.sh <<'WRAPPER'
set -eu
cd "$1"
shift
test -f "$1"
shift
java="$1"
shift
for flag do
    case "$flag" in
        -Dorg.lwjgl.sdl.libname=*)
            exec "$java" "$flag" SdlProbe.java "$PWD/qa-sdl.dylib" </dev/null >/dev/null 2>&1
            ;;
    esac
done
exit 71
WRAPPER
        ''', "Could not prepare the trusted SDL library and synthetic Java consumer")
        guest_check(ui, base + r'''
            cfg=WoolSource/instance.cfg
            sed -E -i '' '/^(OverrideNativeWorkarounds|UseNativeGLFW|CustomGLFWPath|ConfigVersion)=/d' "$cfg"
            printf '%s\n' 'ConfigVersion=1.3' 'OverrideConsole=true' 'ShowConsole=false' 'ShowConsoleOnError=false'                 'OverrideCommands=true' 'OverrideNativeWorkarounds=true' 'UseNativeGLFW=false' 'UseNativeOpenAL=false' 'UseNativeSDL=true' >> "$cfg"
            case "$PWD" in *[!A-Za-z0-9_./-]*) exit 69 ;; esac
            printf 'WrapperCommand=/bin/sh %s %s %s\n' "$PWD/WoolSource/qa-sdl-wrapper.sh" "$PWD/WoolSource" "$tag" >> "$cfg"
            printf 'CustomSDLPath=%s/WoolSource/qa-sdl.dylib\n' "$PWD" >> "$cfg"
        ''', "Could not configure the SDL consumer for this instance")
        run_probe(ui, app, base, set())
        print("The launcher-started synthetic client loaded and mapped the exact custom SDL library.", flush=True)
