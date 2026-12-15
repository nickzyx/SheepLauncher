# SPDX-License-Identifier: GPL-3.0-only
"""Check browser GETs for synthetic mod metadata with a guest-only loopback receiver."""

import time
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .world_refresh import guest_check, set_filter


def exercise(ui, app):
    with fixture(ui, app, "resource_homepage") as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        try:
            guest_check(ui, base + r'''
                mkdir homepage-fixture
                cd homepage-fixture
                cat > server.pl <<'END'
use strict;
use IO::Socket::INET;
my $listener = IO::Socket::INET->new(LocalAddr=>"127.0.0.1", LocalPort=>0, Proto=>"tcp", Listen=>8) or die;
my $root = "http://127.0.0.1:" . $listener->sockport;
my $long = "/juniper/" . ("x" x 320) . "/end";
for my $item (["Aster",""],["Birch","file:///synthetic-path"],["Clover","http://test\@127.0.0.1:1/"],["Juniper",$root.$long],["Maple",$root.$long],["Willow",$root."/willow"]) {
    my ($name,$url) = @$item;
    open my $file, ">", "$name.json" or die;
    print {$file} '{"schemaVersion":1,"id":"wool'.lc($name).'","name":"Wool '.$name.'","version":"1.0","contact":{"homepage":"'.$url.'"}}';
    close $file;
}
open my $ready, ">", "ready" or die;
close $ready;
$SIG{PIPE}="IGNORE";
while (my $socket = $listener->accept()) {
    local $SIG{ALRM}=sub {die};
    eval {
        alarm 2;
        my $line = <$socket>;
        while (my $h=<$socket>) {last if $h eq "\r\n"}
        my ($path) = $line =~ m{^GET ([^ ]+) HTTP/};
        if (defined $path && $path ne "/favicon.ico") {
            my $key = $path eq $long ? "long" : $path eq "/willow" ? "willow" : "other";
            open my $receipt, ">>", "$key.hit" or die;
            print {$receipt} "ok\n";
            close $receipt;
        }
        print {$socket} "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
    };
    alarm 0;
    close $socket;
}
END
                nohup /usr/bin/perl "$PWD/server.pl" </dev/null >/dev/null 2>&1 &
                echo "$!" > pid
                for attempt in {1..30}; do test ! -f ready || break; sleep .1; done
                test -f ready
                for name in Aster Birch Clover Juniper Maple Willow; do
                    cp "$name.json" fabric.mod.json
                    /usr/bin/zip -q "$name.jar" fabric.mod.json
                    cp "$name.jar" ../mods/
                done
            ''', "Could not prepare the local homepage listener")
            check(ui, app, base)
        finally:
            guest_check(ui, base + r'''
                cd homepage-fixture
                test -f pid || exit 0
                pid=$(cat pid)
                [[ "$pid" =~ ^[0-9]+$ ]] || exit 76
                if kill -0 "$pid" 2>/dev/null; then
                    ps -p "$pid" -o command= | grep -Fq "/usr/bin/perl $PWD/server.pl" || exit 77
                    kill "$pid"
                    for attempt in {1..30}; do kill -0 "$pid" 2>/dev/null || exit 0; sleep .1; done
                    exit 78
                fi
            ''', "The tagged local homepage listener did not stop")


def check(ui, app, base):
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Mods", name="Mods").click()
    action = ax.get_by_id("installed-resource-open-homepages", name="Open Homepages")
    action.wait_until_visible()
    action.expect_disabled()
    rows = [ax.get_by_id(f"mod-row/{index}", name="Wool " + name)
            for index, name in enumerate(("Aster", "Birch", "Clover", "Juniper", "Maple", "Willow"))]
    for row in rows[:3]:
        row.click()
        row.expect_selected()
        action.expect_disabled()
    print("Homepage QA invalid links disabled", flush=True)
    rows[3].click()
    action.wait_until_actionable()
    if not {"AXButton", "AXPress", "id"}.issubset(action.inspect()):
        raise AssertionError("Missing homepage AX button traits")
    field = ax.get_by_id("instance-content-filter")
    set_filter(ui, field, "", "Aster")
    rows[3].expect_absent()
    action.expect_disabled()
    set_filter(ui, field, "Aster", "")
    rows[3].click()
    rows[3].expect_selected()
    print("Homepage QA range", flush=True)
    position = ui.wait("Wool Willow", exact=True)
    ui.screen.mouseMove(*position)
    time.sleep(.25)
    ui.screen.keyDown("shift")
    try:
        time.sleep(.25)
        ui.screen.mouseDown(1)
        time.sleep(.15)
        ui.screen.mouseUp(1)
        time.sleep(.25)
    finally:
        ui.screen.keyUp("shift")
    for row in rows[3:]:
        row.expect_selected()
    guest_check(ui, base + 'cd homepage-fixture && test ! -e long.hit && test ! -e willow.hit', "Unexpected early request")
    print("Homepage QA selected", flush=True)
    action.click()
    guest_check(ui, base + r'''
        cd homepage-fixture
        for attempt in {1..60}; do
            if test -f long.hit && test -f willow.hit; then break; fi
            sleep .25
        done
        sleep 1
        test -f long.hit || exit 61
        test -f willow.hit || exit 62
        test ! -f other.hit || exit 63
        test "$(wc -l < long.hit)" -eq 1 && test "$(wc -l < willow.hit)" -eq 1 || exit 64
        for name in Aster Birch Clover Juniper Maple Willow; do
            cmp -s "$name.jar" "../mods/$name.jar"
        done
        test "$(cat ../mods/check)" = original
    ''', "Expected exact single browser requests and unchanged archives")
    print("Homepage QA verified exact unique browser requests", flush=True)
