# SPDX-License-Identifier: GPL-3.0-only
"""Check Network preference persistence and guest loopback consumers."""

from collections import Counter
from contextlib import contextmanager
import json
import shlex

from . import open_page
from ..instance_content.server_refresh import servers_dat
from ..instance_content.world_refresh import guest_check
from ..launching.download_failures import synthetic_version
from ..launching.stop import preserve_workspace

FIELDS = {
    "concurrent_tasks": ("NumberOfConcurrentTasks", "Concurrent task limit", 1, 10),
    "concurrent_downloads": ("NumberOfConcurrentDownloads", "Concurrent download limit", 1, 6),
    "network_retry_limit": ("NetworkRetryLimit", "Network retry limit", 0, 2),
    "network_timeout": ("RequestTimeout", "HTTP timeout (seconds)", 0, 15),
}

# Every listener and child has a deadline. Only synthetic request names and
# loopback timings enter the journal. No request headers are saved.
MOCK = r"""
use strict;
use warnings;
use Fcntl qw(:flock);
use IO::Select;
use IO::Socket::INET;
use POSIX qw(_exit);
use Time::HiRes qw(time);

my ($mode, $delay) = @ARGV;
my $server = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => 0,
                                   Proto => "tcp", Listen => 16) or die;
open my $port, ">", "port.next" or die;
print {$port} $server->sockport;
close $port;
rename "port.next", "port" or die;
$SIG{CHLD} = "IGNORE";
$SIG{PIPE} = "IGNORE";
alarm 240;

sub event {
    my ($id, $kind, $name) = @_;
    open my $log, ">>", "events" or die;
    flock($log, LOCK_EX) or die;
    printf {$log} "%s %s %s %.6f\n", $id, $kind, $name, time;
    close $log;
}

my $id = 0;
while (my $socket = $server->accept()) {
    ++$id;
    my $pid = fork();
    if (!defined($pid) || $pid) { close $socket; next; }
    close $server;
    alarm 10;
    $socket->autoflush(1);
    my ($name, $response);
    if ($mode eq "task") {
        _exit(0) unless sysread($socket, my $handshake, 512);
        $name = "ping";
        my $status = '{"players":{"online":2,"max":8}}';
        my $packet = "\0" . chr(length($status)) . $status;
        $response = chr(length($packet)) . $packet;
    } else {
        my $request = <$socket> // "";
        while (my $line = <$socket>) { last if $line eq "\r\n"; }
        ($name) = $request =~ m{^GET /((?:accepted|second|missing|blocked)\.jar) HTTP/};
        _exit(0) unless defined $name;
        my ($code, $body) = ("200 OK", "fixture");
        if ($name eq "missing.jar") { ($code, $body) = ("404 Not Found", ""); }
        if ($name eq "blocked.jar") { ($code, $body) = ("403 Forbidden", ""); }
        $response = "HTTP/1.1 $code\r\nContent-Length: " . length($body)
                  . "\r\nConnection: close\r\n\r\n$body";
    }
    event($id, "start", $name);
    if ($mode eq "task") {
        select undef, undef, undef, $delay;
    } elsif (IO::Select->new($socket)->can_read($delay)) {
        event($id, "disconnect", $name);
        close $socket;
        _exit(0);
    }
    event($id, "reply", $name);
    print {$socket} $response;
    close $socket;
    _exit(0);
}
"""


def stop(ui, app):
    if ui.process and ui.process.poll() is None:
        ui.stop(app, menu=False)


@contextmanager
def preferences(ui, app, root):
    keys = "|".join(key for key, _, _, _ in FIELDS.values())
    base = root + f"""
        cfg=../sheeplauncher.cfg
        keys='^({keys})='
        test -f "WoolSource/$tag" && test ! -L WoolSource
        test -f "$cfg" && test ! -L "$cfg"
        test "$(head -1 "$cfg")" = '[General]'
    """
    guest_check(ui, base + r"""
        set -C
        sed -En "/$keys/p" "$cfg" > WoolSource/network-before
    """, "Could not preserve the guest Network preferences")
    try:
        values = "\\n".join(f"{key}={default}" for key, _, _, default in FIELDS.values())
        guest_check(ui, base + f"""
            printf '%b\\n' '{values}' > WoolSource/network-defaults
            sed -E -i '' "/$keys/d" "$cfg"
            sed -i '' '1r WoolSource/network-defaults' "$cfg"
        """, "Could not seed the guest Network preferences")
        yield base
    finally:
        stop(ui, app)
        guest_check(ui, base + r"""
            test -f WoolSource/network-before && test ! -L WoolSource/network-before
            sed -E -i '' "/$keys/d" "$cfg"
            sed -i '' '1r WoolSource/network-before' "$cfg"
            sed -En "/$keys/p" "$cfg" | cmp -s - WoolSource/network-before
        """, "Could not restore the original Network preferences")


@contextmanager
def server(ui, base, mode, value, delay):
    mock = f"WoolSource/network-{mode}-{value}"
    script = base + f"\nmock={mock}\n"
    guest_check(ui, script + 'mkdir "$mock"', "Could not create a tagged loopback directory")
    try:
        guest_check(ui, script + f"""
            cd "$mock"
            cat > mock.pl <<'PERL'
{MOCK}
PERL
            : > events
            nohup /usr/bin/perl "$PWD/mock.pl" {mode} {delay} </dev/null >/dev/null 2>&1 &
            echo "$!" > pid
            for attempt in {{1..30}}; do
                if test -s port; then exit 0; fi
                sleep 0.1
            done
            exit 81
        """, "Could not start the Network loopback fixture")
        port = ui.shell(script + 'cat "$mock/port"')
        if not port.isascii() or not port.isdigit() or not 1024 <= int(port) <= 65535:
            raise AssertionError("The Network fixture did not allocate a valid ephemeral port")
        yield port, script
    finally:
        guest_check(ui, script + r"""
            cd "$mock"
            if test ! -f pid; then exit 0; fi
            pid=$(cat pid)
            [[ "$pid" =~ ^[0-9]+$ ]]
            if kill -0 "$pid" 2>/dev/null; then
                ps -p "$pid" -o command= | grep -Fq "/usr/bin/perl $PWD/mock.pl"
                kill "$pid"
                for attempt in {1..30}; do
                    if ! kill -0 "$pid" 2>/dev/null; then exit 0; fi
                    sleep 0.1
                done
                exit 82
            fi
        """, "Could not stop the tagged Network loopback listener")


def open_network(ui, app, key, label):
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").wait_until_visible(45)
    open_page(ui, app, "General")
    ax.get_by_id("launcher-settings-search").fill("Network")
    ax.get_by_id("preferences-navigation/General", name="General").click()
    return ax, ax.get_by_id(key, name=label).wait_until_visible()


def saved(ui, base, key, value):
    guest_check(ui, base + f"""
        for attempt in {{1..40}}; do
            if test "$(sed -n 's/^{key}=//p' "$cfg")" = {value}; then exit 0; fi
            sleep 0.2
        done
        exit 83
    """, f"{key} did not persist as {value}")


def configure(ui, app, base, mode, previous, value, *, invalid=False):
    key, label, minimum, _ = FIELDS[mode]
    ui.launch(app)
    ax, field = open_network(ui, app, key, label)
    field.run("value", value=str(previous))
    print(f"{label}: verified starting value {previous}.", flush=True)
    if invalid:
        error_label = label.removesuffix(" (seconds)")
        for invalid_value in (minimum - 1, 100):
            field.fill(str(invalid_value))
            status = ax.within("preferences-status-dialog").get_by_id("preferences-status", name=f"{error_label} must be between {minimum} and 99.")
            status.wait_until_visible()
            saved(ui, base, key, previous)
            field.fill(str(previous))
            ax.get_by_id("preferences-status-dialog").expect_absent()
        print(f"{label} rejected both out-of-range edits and kept the previous saved value.", flush=True)
    decrement = ax.get_by_id(f"{key}/Decrease", name=f"Decrease {label}")
    increment = ax.get_by_id(f"{key}/Increase", name=f"Increase {label}")
    field.fill(str(minimum))
    saved(ui, base, key, minimum)
    decrement.expect_disabled()
    increment.click()
    saved(ui, base, key, minimum + 1)
    decrement.click()
    saved(ui, base, key, minimum)
    if mode == "concurrent_tasks" and invalid:
        increment.focus()
        ui.key("space")
        field.run("value", value=str(minimum + 1))
        saved(ui, base, key, minimum + 1)
        print("One focused Space increased the task limit by one.", flush=True)
    field.fill("99")
    saved(ui, base, key, 99)
    increment.expect_disabled()
    field.fill(str(value))
    saved(ui, base, key, value)
    ax.get_by_id("preferences-status").expect_absent()
    stop(ui, app)
    ui.launch(app)
    _, field = open_network(ui, app, key, label)
    field.run("value", value=str(value))
    print(f"{label} saved {value} and reopened with that value after restarting Sheep.", flush=True)
    stop(ui, app)


def records(ui, script):
    return [line.split() for line in ui.shell(script + 'cat "$mock/events"').splitlines()]


def peak_concurrency(events):
    active = set()
    peak = 0
    for identifier, kind, _, _ in events:
        if kind == "start":
            active.add(identifier)
            peak = max(peak, len(active))
        else:
            active.remove(identifier)
    if active:
        raise AssertionError("The loopback journal has unfinished requests.")
    return peak


def task_probe(ui, app, base, limit):
    with server(ui, base, "task", limit, 1.25) as (port, script):
        address = f"127.0.0.1:{port}"
        guest_check(ui, base + "cd WoolSource/.minecraft\n"
                    + servers_dat([("Fixture Grove", address), ("Fixture Fern", address)])
                    + "cp servers.dat network-expected", "Could not seed a synthetic server list")
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").click(45)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Servers", name="Servers").click()
        for index in range(2):
            ax.get_by_id(f"instance-server-status/{index}", name="Online · 2/8 players").wait_until_visible(20)
        guest_check(ui, base + "cd WoolSource/.minecraft; cmp -s servers.dat network-expected",
                    "Refreshing the synthetic status rewrote the saved server list")
        events = records(ui, script)
        starts = Counter(name for _, kind, name, _ in events if kind == "start")
        if starts != {"ping": 2} or peak_concurrency(events) != limit:
            raise AssertionError(f"Server status did not observe exactly {limit} simultaneous requests")
        stop(ui, app)
        print(f"Server status checked both loopback entries and observed a peak of {limit} active requests.", flush=True)


def download_probe(ui, app, base, mode, value):
    delay = 3 if mode == "network_timeout" else 1.25 if mode == "concurrent_downloads" else 0.01
    with server(ui, base, "http", value, delay) as (port, script):
        tag = ui.shell(base + 'printf %s "$tag"')
        pool = f"{tag}-{value}"
        version = json.loads(synthetic_version(f"qa.network.{pool}", f"http://127.0.0.1:{port}"))
        # The permanent 404 main jar prevents this fixture from ever starting Minecraft.
        accepted = version["mainJar"]
        missing, blocked = version["libraries"]
        version["mainJar"] = missing
        blocked["downloads"]["artifact"]["url"] = f"http://127.0.0.1:{port}/blocked.jar"
        if mode == "concurrent_downloads":
            second = json.loads(json.dumps(accepted).replace("accepted", "second"))
            version["libraries"] = [accepted, second]
        elif mode == "network_retry_limit":
            version["libraries"] = [blocked]
        else:
            version["libraries"] = [accepted]
        patch = shlex.quote(json.dumps(version))
        guest_check(ui, base + f"""
            mkdir -p WoolSource/patches
            printf '%s\\n' {patch} > WoolSource/patches/net.minecraft.json
            cp WoolSource/patches/net.minecraft.json WoolSource/network-patch-before
            printf 'OverrideConsole=true\\nShowConsole=false\\nShowConsoleOnError=false\\n' >> WoolSource/instance.cfg
        """, "Could not prepare tagged Network library metadata")
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").click(45)
        ax.get_by_id("sidebar-launch", name="Launch").click()
        dialog = ax.within("launch-download-failure-dialog")
        try:
            dialog.get_by_id("launch-download-failure-close", name="Done").wait_until_visible(60).click()
        except Exception:
            requests = Counter(name for _, kind, name, _ in records(ui, script) if kind == "start")
            print(f"Loopback request counts before the failure dialog: {dict(requests)}", flush=True)
            raise
        ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable()
        stop(ui, app)

        events = records(ui, script)
        starts = Counter(name for _, kind, name, _ in events if kind == "start")
        present = []
        if mode == "concurrent_downloads":
            if starts != {"accepted.jar": 1, "second.jar": 1, "missing.jar": 1} or peak_concurrency(events) != value:
                raise AssertionError(f"Library preparation did not observe exactly {value} simultaneous requests")
            present = ["accepted", "second"]
            print(f"Library preparation observed a peak of {value} active requests.", flush=True)
        elif mode == "network_retry_limit":
            if starts != {"blocked.jar": 1 + value, "missing.jar": 1}:
                raise AssertionError(f"Expected {value} retries of HTTP 403 and no retries for HTTP 404")
            print(f"HTTP 403 retried {value} times and HTTP 404 was requested once.", flush=True)
        else:
            if starts != {"accepted.jar": 1, "missing.jar": 1}:
                raise AssertionError("Expected one request for each timeout fixture artifact")
            for name in starts:
                outcomes = [(kind, float(at)) for _, kind, file, at in events if file == name]
                expected = "disconnect" if value else "reply"
                if len(outcomes) != 2 or outcomes[1][0] != expected:
                    raise AssertionError(f"Expected {expected} with HTTP timeout set to {value}")
                elapsed = outcomes[1][1] - outcomes[0][1]
                if value and not 0.5 <= elapsed < delay:
                    raise AssertionError("The HTTP disconnect did not occur within the timeout window")
            if not value:
                present = ["accepted"]
            print(f"HTTP timeout {value} produced the expected outcome for a {delay}-second delay.", flush=True)

        cache = f"../libraries/qa/network/{pool}"
        checks = ['cmp -s WoolSource/patches/net.minecraft.json WoolSource/network-patch-before',
                  'test ! -e WoolSource/.minecraft/logs/latest.log']
        for name in ("missing", "blocked", "accepted", "second"):
            file = f"{cache}/{name}/1/{name}-1.jar"
            checks.append(f'test ! -L {file}')
            checks.append(f'test "$(cat {file})" = fixture' if name in present else f'test ! -e {file}')
        guest_check(ui, base + "\n".join(checks), "Unexpected Network library cache, patch or Minecraft startup")


def exercise(ui, app, mode):
    _, _, minimum, default = FIELDS[mode]
    values = (1, 2) if minimum else (0, 2 if mode == "network_retry_limit" else 1)
    with preserve_workspace(ui, app, playable=mode != "concurrent_tasks") as root:
        with preferences(ui, app, root) as base:
            try:
                if mode == "network_timeout":
                    guest_check(ui, base + r"""
                        sed -E -i '' '/^NetworkRetryLimit=/s/=.*/=0/' "$cfg"
                    """, "Could not isolate retries in the loopback fixture")
                previous = default
                for index, value in enumerate(values):
                    configure(ui, app, base, mode, previous, value, invalid=index == 0)
                    if mode == "concurrent_tasks":
                        task_probe(ui, app, base, value)
                    else:
                        download_probe(ui, app, base, mode, value)
                    previous = value
            finally:
                stop(ui, app)
                guest_check(ui, base + r"""
                    for value in 0 1 2; do
                        cache="../libraries/qa/network/$tag-$value"
                        test ! -L "$cache"
                        if test -d "$cache"; then rm -rf -- "$cache"; fi
                    done
                """, "Could not remove the tagged Network library cache")
