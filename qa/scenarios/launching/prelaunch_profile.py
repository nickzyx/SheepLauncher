# SPDX-License-Identifier: GPL-3.0-only
"""Check profile replacement across the pre-launch command and deferred save."""
from . import expect_console_diagnostic
from ..instance_settings.command_variables import guest_check
from .restart import command_fixture, release_command, wait_for_marker


GUARDED_SAVE = "Discarding a pending component profile save because the file changed on disk"
CONFLICT = "Instance update failed because: Conflicting requirements detected during dependency checking!"


def fresh_log_contains(base, message):
    # Only the matching exit status crosses the guest boundary.
    return base + f'''
        for report in ../../logs/*-0.log; do
            test -f "$report" && test ! -L "$report" || continue
            inode=$(stat -f '%i' "$report")
            offset=$(awk -v id="$inode" '$1==id {{print $2}}' qa-log-offsets)
            offset=${{offset:-0}}
            if test "$(stat -f '%z' "$report")" -lt "$offset"; then offset=0; fi
            if tail -c "+$((offset+1))" "$report" | grep -F '{message}' >/dev/null; then exit 0; fi
        done
        exit 1
    '''


def exercise(ui, app, *, case="conflict"):
    script = '''
test "$(wc -l < qa-attempts)" -eq 1
sleep 2
# The first resolution has populated metadata in memory, but not flushed it.
cmp -s ../qa-original.json ../mmc-pack.json
if [ -f ../qa-next-minecraft.json ]; then
    cp ../qa-next-minecraft.json ../patches/net.minecraft.next
    mv ../patches/net.minecraft.next ../patches/net.minecraft.json
fi
cp ../qa-external.json ../mmc-pack.next
mv ../mmc-pack.next ../mmc-pack.json
sleep 6
cmp -s ../qa-external.json ../mmc-pack.json
touch qa-preserved
IFS= read -r release < qa-gate
'''
    setup = '''
        mkdir patches
        cat > patches/net.minecraft.json <<'JSON'
{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","version":"1.20.1","compatibleJavaMajors":[17]}
JSON
        mkfifo .minecraft/qa-gate
        cp mmc-pack.json qa-original.json
    '''
    if case == "malformed":
        setup += """printf '%s' '{invalid' > qa-external.json"""
    elif case == "conflict":
        setup += '''
            cat > patches/qa.one.json <<'JSON'
{"formatVersion":1,"uid":"qa.one","name":"One","version":"1","requires":[{"uid":"qa.shared","equals":"1"}]}
JSON
            cat > patches/qa.two.json <<'JSON'
{"formatVersion":1,"uid":"qa.two","name":"Two","version":"1","requires":[{"uid":"qa.shared","equals":"2"}]}
JSON
            cat > qa-external.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true},
{"uid":"qa.one","version":"1"},{"uid":"qa.two","version":"1"}]}
JSON
        '''
    elif case == "java":
        setup += '''
            cat > qa-next-minecraft.json <<'JSON'
{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","version":"1.21.1","compatibleJavaMajors":[21]}
JSON
            cat > qa-external.json <<'JSON'
{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true}]}
JSON
        '''
    else:
        raise ValueError("Unknown pre-launch profile case.")
    with command_fixture(ui, app, script, extra_setup=setup) as (base, ax):
        guest_check(ui, base + '''
            # Rewrite the original cache-free components after selecting the instance.
            cp qa-original.json mmc-pack.next
            mv mmc-pack.next mmc-pack.json
            : > qa-log-offsets
            for report in ../../logs/*-0.log; do
                test -f "$report" && test ! -L "$report" || continue
                stat -f '%i %z' "$report" >> qa-log-offsets
            done
        ''', "Could not prepare the pre-launch profile check.")
        launch = ax.get_by_id("sidebar-launch")
        ax.get_by_id("launcher-error").expect_absent()
        launch.click()
        # Account service backoff can delay the command itself. Measure the
        # deferred-save interval only once the synthetic command is running.
        wait_for_marker(ui, base, 'test -s .minecraft/qa-attempts',
                        "The pre-launch command never started.")
        wait_for_marker(ui, base, 'test -f .minecraft/qa-preserved',
                        "The profile replacement did not survive the deferred save interval.", 30)
        guest_check(ui, fresh_log_contains(base, GUARDED_SAVE),
                    "The pending save guard was not observed during the held command.")
        release_command(ui, base)
        if case == "malformed":
            # Search only the stable prefix. Keep the guest path private.
            expect_console_diagnostic(ax, "Instance update failed because: Couldn't parse file:")
            guest_check(ui, fresh_log_contains(base, "Failed to load the component config"),
                        "The launch did not diagnose the malformed external profile.")
        elif case == "conflict":
            expect_console_diagnostic(ax, CONFLICT)
        else:
            expect_console_diagnostic(ax, "Incompatible Java major version")
        ui.stop(app, menu=False)
        guest_check(ui, base + 'test "$(wc -l < .minecraft/qa-attempts)" -eq 1',
                    "Reloading the profile repeated the pre-launch command.")
        if case == "malformed":
            guest_check(ui, base + 'cmp -s qa-external.json mmc-pack.json',
                        "The malformed external profile changed after failed launch or shutdown.")
        elif case == "conflict":
            guest_check(ui, base + '''
                test "$(plutil -extract components.1.uid raw -o - mmc-pack.json)" = qa.one
                test "$(plutil -extract components.2.uid raw -o - mmc-pack.json)" = qa.two
            ''', "The conflicting external profile was lost after failed launch or shutdown.")
        else:
            guest_check(ui, base + '''
                test "$(plutil -extract components.0.version raw -o - mmc-pack.json)" = 1.21.1
                cmp -s qa-next-minecraft.json patches/net.minecraft.json
                grep -Fqx "JavaPath=$HOME/SheepQA/runtime/java17/bin/java" instance.cfg
                grep -iqx 'AutomaticJava=false' instance.cfg
            ''', "The changed Java requirement or explicit Java choice was lost after failed launch or shutdown.")
        print("The external edit survived the deferred save and failed validation after one command.", flush=True)
