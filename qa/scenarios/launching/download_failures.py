# SPDX-License-Identifier: GPL-3.0-only
"""Check launch download diagnostics against a tagged guest loopback server."""
import hashlib
import json
import shlex
import time

from . import expect_quiet_abort
from .stop import preserve_workspace
from ..instance_content.world_refresh import guest_check


SERVER = r'''
use strict;
use warnings;
use IO::Socket::INET;

my $listener = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => 0,
                                    Proto => "tcp", Listen => 8) or die;
open my $port, ">", "download-port.next" or die;
print {$port} $listener->sockport;
close $port;
rename "download-port.next", "download-port" or die;
$SIG{PIPE} = "IGNORE";
while (my $socket = $listener->accept()) {
    my $request = <$socket> // "";
    while (my $header = <$socket>) {
        last if $header eq "\r\n";
    }
    my ($file) = $request =~ m{^GET /([a-z]+\.jar)(?:\?| )};
    $file //= "unknown";
    open my $counts, ">>", "download-counts" or die;
    print {$counts} "$file\n";
    close $counts;
    if (-f "download-hold") {
        sleep 30;
        close $socket;
        next;
    }
    my ($code, $body) = ("404 Not Found", "");
    if ($file eq "accepted.jar") {
        ($code, $body) = ("200 OK", "fixture");
    } elsif ($file eq "blocked.jar") {
        $code = "403 Forbidden";
    }
    my $size = length($body);
    print {$socket} "HTTP/1.1 $code\r\nContent-Length: $size\r\nConnection: close\r\n\r\n$body";
    close $socket;
}
'''


def synthetic_version(group, base_url):
    def library(name, query=""):
        artifact = {
            "url": f"{base_url}/{name}.jar{query}",
            "path": f"{group.replace('.', '/')}/{name}/1/{name}-1.jar",
            "sha1": hashlib.sha1(b"fixture").hexdigest(),
            "size": len(b"fixture"),
        }
        return {"name": f"{group}:{name}:1", "downloads": {"artifact": artifact}}

    return json.dumps({
        "formatVersion": 1,
        "uid": "net.minecraft",
        "version": "1.20.1",
        "name": "Synthetic Download Fixture",
        "mainClass": "qa.unused.Main",
        "mainJar": library("accepted"),
        "libraries": [library("missing"), library("blocked", "?synthetic-private=fixture")],
    })


def exercise(ui, app):
    with preserve_workspace(ui, app) as root:
        fixture = root + r'''
            test -f "WoolSource/$tag"
            cache="../libraries/qa/downloads/$tag"
            cd WoolSource
        '''
        cleanup = root + r'''
            set -o pipefail
            test -f "WoolSource/$tag"
            if test -f WoolSource/download-pid; then
                pid=$(cat WoolSource/download-pid)
                [[ "$pid" =~ ^[0-9]+$ ]]
                if kill -0 "$pid" 2>/dev/null; then
                    ps -p "$pid" -o command= | grep -Fq "/usr/bin/perl $PWD/WoolSource/download-fixture.pl"
                    kill "$pid"
                fi
            fi
            cache="../libraries/qa/downloads/$tag"
            test ! -L "$cache"
            rm -rf -- "$cache"
            printf '' | /usr/bin/pbcopy
        '''
        try:
            guest_check(ui, fixture + f'''
                cat > download-fixture.pl <<'MOCK'
{SERVER}
MOCK
                nohup /usr/bin/perl "$PWD/download-fixture.pl" </dev/null >/dev/null 2>&1 &
                echo "$!" > download-pid
                for attempt in {{1..30}}; do
                    if test -s download-port; then exit 0; fi
                    sleep 0.1
                done
                exit 81
            ''', "Could not start the tagged download server")
            port = ui.shell(fixture + "cat download-port")
            if not port.isascii() or not port.isdigit() or not 1024 <= int(port) <= 65535:
                raise AssertionError("The loopback download server has no valid port")
            tag = ui.shell(fixture + 'printf %s "$tag"')
            base_url = f"http://127.0.0.1:{port}"
            patch = shlex.quote(synthetic_version(f"qa.downloads.{tag}", base_url))
            guest_check(ui, fixture + f'''
                mkdir patches
                printf '%s\n' {patch} > patches/net.minecraft.json
                cp patches/net.minecraft.json patch-before
                printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> instance.cfg
            ''', "Could not create the synthetic launcher metadata")

            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            launch = ax.get_by_id("sidebar-launch", name="Launch")
            launch.click()
            dialog_id = "launch-download-failure-dialog"
            ax.get_by_id(dialog_id, name="Download Failed: WoolSource").wait_until_visible(120)
            dialog = ax.within(dialog_id)
            for index, name in enumerate(("blocked", "missing")):
                url = f"{base_url}/{name}.jar"
                dialog.get_by_id(f"launch-download-file-{index}", name=f"{name}.jar").wait_until_visible()
                dialog.get_by_id(f"launch-download-url-{index}", name=url).wait_until_visible()
                dialog.get_by_id(f"launch-download-reason-{index}").wait_until_visible()
                copy = dialog.get_by_id(f"launch-download-copy-url-{index}", name="Copy URL")
                if not {"AXButton", "AXPress", "id"}.issubset(copy.inspect()):
                    raise AssertionError("The per-file copy button has no accessible press action")
                copy.click()
                dialog.get_by_id("launch-download-copied", name="URL copied").wait_until_visible()
                guest_check(ui, f'test "$(/usr/bin/pbpaste)" = {shlex.quote(url)}',
                            "Per-file clipboard content differed from the reported URL")

            dialog.get_by_id("launch-download-copy-report", name="Copy Report").click()
            dialog.get_by_id("launch-download-copied", name="Report copied").wait_until_visible()
            guest_check(ui, fixture + r'''
                set -o pipefail
                /usr/bin/pbpaste > download-report
                grep -Fqx WoolSource download-report
                grep -Fqx blocked.jar download-report
                grep -Fqx missing.jar download-report
                server="http://127.0.0.1:$(cat download-port)"
                grep -Fqx "$server/blocked.jar" download-report
                grep -Fqx "$server/missing.jar" download-report
                grep -Fq 'Forbidden' download-report
                grep -Fq 'Not Found' download-report
                if grep -Eq 'accepted\.jar|synthetic-private' download-report; then exit 72; fi
                test "$(grep -Fxc missing.jar download-counts)" = 1
                grep -Fqx blocked.jar download-counts
                test "$(cat "../../${cache#../}/accepted/1/accepted-1.jar")" = fixture
                test ! -e "../../${cache#../}/blocked/1/blocked-1.jar"
                test ! -e "../../${cache#../}/missing/1/missing-1.jar"
                cmp -s patches/net.minecraft.json patch-before
                test ! -e .minecraft/logs/latest.log
                rm -- download-report
            ''', "The copied reasons, library cache or saved instance did not match the failure")
            dialog.get_by_id("launch-download-failure-close", name="Done").click()
            ax.get_by_id(dialog_id).expect_absent()
            launch.wait_until_actionable()
            ui.stop(app, menu=False)

            guest_check(ui, fixture + "touch download-hold; : > download-counts",
                        "Could not prepare the delayed cancellation case")
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            launch = ax.get_by_id("sidebar-launch", name="Launch")
            launch.wait_until_actionable()
            ax.get_by_id(dialog_id).expect_absent()
            launch.click()
            deadline = time.monotonic() + 90
            while ui.shell(fixture + "if test -s download-counts; then echo ready; fi") != "ready":
                if time.monotonic() >= deadline:
                    raise TimeoutError("The restarted launch did not reach the delayed server")
                time.sleep(0.25)
            cancel = ax.get_by_id("cancel-launch", name="Cancel Launch").wait_until_visible()
            if "AXPress" in cancel.inspect():
                cancel.click()
            else:
                print("Cancel Launch exposes its AX label but uses a visual click for activation.", flush=True)
                ui.click("Cancel Launch")
            launch.wait_until_actionable(20)
            expect_quiet_abort(ax)
            ax.get_by_id(dialog_id).expect_absent()
            guest_check(ui, fixture + "cmp -s patches/net.minecraft.json patch-before; test ! -e .minecraft/logs/latest.log",
                        "Cancellation changed the saved instance or started Minecraft")
            ui.stop(app, menu=False)
        finally:
            guest_check(ui, cleanup, "Could not clean up the tagged launch download fixture")
