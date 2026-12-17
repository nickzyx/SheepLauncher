# SPDX-License-Identifier: GPL-3.0-only
"""Check Java policy against known synthetic pins and installed guest metadata."""

from .catalog_filter_refresh import majors
from .instance_detect import guest_check
from .instance_download import INDEX
from .instance_memory_notice import open_java
from .pins import isolated_pins, preferences, save
from ..instance_management.copy import fixture


def global_page(ui, app, *, scenario):
    ui.launch(app)
    ui.ax(app).get_by_id("instance/Seed", name="WoolTest").wait_until_visible(45)
    scenario(ui, app)
    ui.stop(app, menu=False)


def action(locator):
    locator.wait_until_actionable(60)
    if not {"AXButton", "AXPress", "id"}.issubset(locator.inspect()):
        raise AssertionError("Expected an accessible Java action")
    return locator


def pin_majors(ui, app):
    with isolated_pins(ui, app, custom=True):
        ax = preferences(ui, app, first=True)
        defaults = {8, 17, 21, 25}
        metadata = majors(ui, "net.minecraft.java")
        if not metadata - defaults or 97 in metadata:
            raise AssertionError("Cannot distinguish Mojang metadata from default and saved Java majors")
        for major in sorted(defaults | metadata | {97}):
            print("Checking Java pin row", major, flush=True)
            action(ax.get_by_id(f"java-pin-edit/{major}", name=f"Edit Java {major} pin"))
        print("Default, metadata and custom saved pin rows available.", flush=True)
        action(ax.get_by_id("java-pin/97/detect", name="Detect")).click()
        picker = ax.within("java-detection")
        refresh = picker.get_by_id("java-detect-refresh", name="Refresh")
        empty = picker.get_by_id("java-detect-empty", name="No matching Java installations were detected.")
        select = picker.get_by_id("java-detect-select", name="Select")
        refresh.wait_until_actionable(30)
        empty.wait_until_visible()
        select.expect_disabled()
        refresh.click()
        refresh.wait_until_actionable(30)
        empty.wait_until_visible()
        select.expect_disabled()
        picker.get_by_id("java-detect-cancel", name="Cancel").click()
        ax.get_by_id("java-detection").expect_absent()
        print("Java 97 Detect stayed empty across refresh and canceled with no selection.", flush=True)
        save(ui, ax, "", "/bin/sh", "resolved")
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        for major in (17, 97):
            action(ax.get_by_id(f"java-pin-edit/{major}", name=f"Edit Java {major} pin")).click()
            ax.get_by_id("java-pin-path", name="Pinned Java executable").run("value", value="/bin/sh")
            ui.key("esc")
        ui.stop(app, menu=False)
        print("Saving a standard pin preserved the custom pin after restart.", flush=True)


def instance_sources(ui, app, case):
    versions = {"providers": "1.21.1", "empty": "", "missing": "wool-unknown-minecraft"}
    version = versions[case]
    with fixture(ui, app, "java_sources") as root:
        base = root + r"""
            cfg=WoolSource/instance.cfg
            java="$HOME/SheepQA/sheep/java"
            test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg" && test ! -L "$java"
        """ + INDEX
        guest_check(ui, base + r"""
            printf 'OverrideJavaLocation=true\nJavaPath=\nAutomaticJava=true\n' >> "$cfg"
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"VERSION","important":true}]}' > WoolSource/mmc-pack.json
            list_runtimes > WoolSource/before
        """.replace("VERSION", version))
        ax = open_java(ui, app)
        ax.get_by_id("instance-java-open-download").click()
        panel = ax.within("java-download-catalog")
        refresh = panel.get_by_id("java-catalog-refresh")
        checkbox = panel.get_by_id("java-catalog-recommended", name="Recommended")
        refresh.wait_until_actionable(90)
        checkbox.expect_checked()
        if not {"AXCheckBox", "AXPress", "id"}.issubset(checkbox.inspect()):
            raise AssertionError("Missing Java recommendation checkbox")
        panel.get_by_id("java-catalog-provider/mojang", name="Mojang, selected").expect_disabled()
        panel.get_by_id("java-catalog-error").expect_absent()
        if case == "providers":
            for key, label in (("adoptium", "Adoptium"), ("azul", "Azul Zulu"), ("ibm", "IBM Semeru Open"), ("mojang", "Mojang")):
                ident = "java-catalog-provider/" + key
                action(panel.get_by_id(ident, name=label)).click()
                refresh.wait_until_actionable(90)
                panel.get_by_id(ident, name=label + ", selected").expect_disabled()
                panel.get_by_id("java-catalog-error").expect_absent()
                checkbox.expect_checked()
                action(panel.get_by_id("java-catalog-major/21", name="Java 21"))
                panel.get_by_id("java-catalog-major/17").expect_absent()
                checkbox.click()
                action(panel.get_by_id("java-catalog-major/17", name="Java 17"))
                checkbox.click()
                checkbox.expect_checked()
                panel.get_by_id("java-catalog-major/17").expect_absent()
                print("Instance compatibility filter verified for", label, flush=True)
        else:
            notice = panel.get_by_id("java-catalog-empty-majors",
                name="Recommended Java versions could not be loaded. Turn off Recommended to see all versions.")
            if case == "missing":
                notice.wait_until_visible()
                if notice.inspect() != ["AXGroup", "id"]:
                    raise AssertionError("Expected accessible unavailable recommendation notice")
                panel.get_by_id("java-catalog-major/17").expect_absent()
                checkbox.click()
            panel.get_by_id("java-catalog-empty-majors").expect_absent()
            for major in majors(ui, "net.minecraft.java"):
                action(panel.get_by_id(f"java-catalog-major/{major}", name=f"Java {major}"))
        action(panel.get_by_id("java-catalog-close", name="Cancel")).click()
        ax.get_by_id("java-download-catalog").expect_absent()
        ax.get_by_id("instance-java-executable").run("value", value="")
        ax.get_by_id("save-settings").expect_disabled()
        ui.stop(app, menu=False)
        guest_check(ui, base + r"""
            list_runtimes > WoolSource/after
            cmp -s WoolSource/before WoolSource/after || exit 61
            ! grep -q '^JavaPath=.' "$cfg" || exit 62
            grep -iqx AutomaticJava=true "$cfg" || exit 63
        """)


def provider_failure(ui, app):
    """Hold a manual refresh, then fail only the guest's metadata service."""
    from ..launcher_settings import open_page

    with fixture(ui, app, "java_error") as root:
        base = root + r"""
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource
            cfg=../../sheeplauncher.cfg
            test -f "$cfg" && test ! -L "$cfg"
            java=../../java
        """ + INDEX
        try:
            guest_check(ui, base + r"""
                cat > "$tag.pl" <<'MOCK'
use strict;
use IO::Socket::INET;
my $listener = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => 0,
                                     Proto => "tcp", Listen => 8) or die;
open my $file, ">", "port" or die;
print {$file} $listener->sockport;
close $file;
$SIG{PIPE} = "IGNORE";
alarm 300;
while (my $socket = $listener->accept()) {
    sysread($socket, my $unused, 1024);
    while (-f "hold") { select undef, undef, undef, 0.1; }
    print {$socket} "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    close $socket;
}
MOCK
                nohup /usr/bin/perl "$PWD/$tag.pl" </dev/null >/dev/null 2>&1 &
                echo "$!" > pid
                for attempt in {1..30}; do
                    if test -s port; then break; fi
                    sleep 0.1
                done
                port=$(cat port)
                [[ "$port" =~ ^[0-9]+$ ]] && test "$port" -gt 1024 && test "$port" -lt 65536 || exit 76
                test "$(head -1 "$cfg")" = '[General]'
                (grep '^MetaURLOverride=' "$cfg" || true) > saved
                (grep '^JavaPath=' "$cfg" || true) > original-java
                list_runtimes > before
                printf 'MetaURLOverride=http://127.0.0.1:%s/\n' "$port" > override
                sed -Ei '' '/^MetaURLOverride=/d' "$cfg"
                sed -i '' '1r override' "$cfg"
            """)
            ui.launch(app)
            ui.ax(app).get_by_id("instance/Seed", name="WoolTest").wait_until_visible(45)
            open_page(ui, app, "Java")
            ax = ui.ax(app)
            ax.get_by_id("manage-java-download").click(45)
            panel = ax.within("java-download-catalog")
            refresh = panel.get_by_id("java-catalog-refresh", name="Refresh")
            refresh.wait_until_actionable(90)
            guest_check(ui, base + "touch hold")
            refresh.click()
            loading = panel.get_by_id("java-catalog-loading", name="Loading Java releases…")
            loading.wait_until_visible()
            if loading.inspect() != ["AXGroup", "id"]:
                raise AssertionError("Expected a loading status")
            refresh.expect_disabled()
            panel.get_by_id("java-catalog-close").expect_disabled()
            panel.get_by_id("java-catalog-provider/ibm").expect_disabled()
            guest_check(ui, base + "rm hold")
            refresh.wait_until_actionable(90)
            error = panel.get_by_id("java-catalog-error").wait_until_visible()
            if error.inspect() != ["AXGroup", "id"]:
                raise AssertionError("Expected an accessible catalog error")
            action(panel.get_by_id("java-catalog-provider/ibm", name="IBM Semeru Open")).click()
            refresh.wait_until_actionable(90)
            panel.get_by_id("java-catalog-provider/ibm", name="IBM Semeru Open, selected").expect_disabled()
            error.wait_until_visible()
            panel.get_by_id("java-catalog-install/0").expect_absent()
            action(panel.get_by_id("java-catalog-close", name="Cancel")).click()
            ax.get_by_id("java-download-catalog").expect_absent()
            ui.stop(app, menu=False)
            guest_check(ui, base + r"""
                list_runtimes > after
                cmp -s before after || exit 82
                (grep '^JavaPath=' "$cfg" || true) | cmp -s - original-java || exit 83
            """)
        finally:
            guest_check(ui, base + "if test -f hold; then rm hold; fi")
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest_check(ui, base + r"""
                if test -f saved; then
                    sed -Ei '' '/^MetaURLOverride=/d' "$cfg"
                    sed -i '' '1r saved' "$cfg"
                    (grep '^MetaURLOverride=' "$cfg" || true) | cmp -s - saved || exit 84
                fi
                if ! test -f pid; then exit 0; fi
                pid=$(cat pid)
                [[ "$pid" =~ ^[0-9]+$ ]]
                if ! kill -0 "$pid" 2>/dev/null; then exit 0; fi
                ps -p "$pid" -o command= | grep -Fq "/usr/bin/perl $PWD/$tag.pl"
                kill "$pid"
                for attempt in {1..30}; do
                    if ! kill -0 "$pid" 2>/dev/null; then exit 0; fi
                    sleep 0.1
                done
                exit 85
            """)
