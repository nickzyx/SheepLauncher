# SPDX-License-Identifier: GPL-3.0-only
"""Exercise screenshot uploads using only a tagged loopback HTTP mock."""

import shlex
import time
import subprocess
from contextlib import contextmanager

from .server_refresh import icon_data
from .world_refresh import guest_check
from ..instance_management.copy import fixture


MOCK = r'''
use strict;
use warnings;
use IO::Socket::INET;
use JSON::PP;

my $listener = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => 0,
                                    Proto => "tcp", Listen => 4) or die;
my $base = "http://127.0.0.1:" . $listener->sockport;
open my $port, ">", "upload-port.tmp" or die;
print {$port} $listener->sockport;
close $port;
rename "upload-port.tmp", "upload-port" or die;
$SIG{PIPE} = "IGNORE";
while (my $socket = $listener->accept()) {
    $socket->autoflush(1);
    my $line = <$socket>;
    my $length = 0;
    while (my $header = <$socket>) {
        last if $header eq "\r\n";
        $length = $1 if $header =~ /^Content-Length: (\d+)/i;
    }
    next if $length > 1048576 || $length == 0;
    my $body = "";
    while (length($body) < $length) {
        last unless read($socket, my $part, $length - length($body));
        $body .= $part;
    }
    my ($path) = $line =~ m{^POST +([^ ]+) +HTTP/};
    my ($kind, $answer, $code) = ("invalid", "{}", "400 Bad Request");
    if (($path // "") eq "/image" && index($body, "\x89PNG\r\n\x1a\n") >= 0) {
        $kind = "image";
        $answer = encode_json({success => JSON::PP::true, data => {
            link => "$base/hosted-image", id => "MockImage", deletehash => "MockHash"}});
        $code = "200 OK";
    } elsif (($path // "") eq "/album" && $body =~ /deletehashes=MockHash&deletehashes=MockHash/) {
        $kind = "album";
        $answer = encode_json({success => JSON::PP::true, data => {id => "MockAlbum", deletehash => "MockAlbumHash"}});
        $code = "200 OK";
    } elsif (defined($path)) {
        $body =~ s/%([0-9A-Fa-f]{2})/chr(hex($1))/ge;
        if ($body =~ /Synthetic sky marker/ && $body !~ /SyntheticPrivateName/) {
            $kind = "paste";
            if ($path eq "/documents") {
                $answer = encode_json({key => "hosted-paste"});
            } elsif ($path eq "/api/v1/pastes") {
                $answer = encode_json({status => "success", result => {id => "hosted-paste"}});
            } elsif ($path eq "/1/log") {
                $answer = encode_json({success => JSON::PP::true, url => "$base/hosted-paste"});
            } else {
                $answer = "$base/hosted-paste";
            }
            $code = "200 OK";
        }
    }
    my $extra = "";
    if (-f "force-redirect") {
        ($code, $answer) = ("307 Temporary Redirect", "{}");
        $extra = "Location: $base/redirected\r\n";
    } elsif (-f "force-upload-error" || ($kind eq "album" && -f "force-album-error")) {
        ($code, $answer) = ("503 Unavailable", "{}");
    }
    open my $counter, ">>", "upload-count" or die;
    print {$counter} "$kind\n";
    close $counter;
    my $size = length($answer);
    print {$socket} "HTTP/1.1 $code\r\n${extra}Content-Length: $size\r\nConnection: close\r\n\r\n$answer";
    close $socket;
}
'''


@contextmanager
def mock_upload(ui, app, mode):
    with fixture(ui, app, mode, unique=True) as root:
        base = root + r'''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource/.minecraft
            set -o pipefail
        '''
        try:
            guest_check(ui, base + f'''
                cat > upload-fixture.pl <<'MOCK'
{MOCK}
MOCK
                nohup /usr/bin/perl "$PWD/upload-fixture.pl" </dev/null >/dev/null 2>&1 &
                echo "$!" > upload-pid
                for attempt in {{1..30}}; do
                    if test -s upload-port; then exit 0; fi
                    sleep 0.1
                done
                exit 81
            ''', "Could not launch the disposable upload mock")
            port = ui.shell(base + "cat upload-port")
            if not port.isascii() or not port.isdigit() or not 1024 <= int(port) <= 65535:
                raise AssertionError("The loopback upload mock did not allocate a port.")
            yield base, f"127.0.0.1:{port}"
        finally:
            guest_check(ui, base + r'''
                if ! test -f upload-pid; then exit 0; fi
                pid=$(cat upload-pid)
                [[ "$pid" =~ ^[0-9]+$ ]]
                if ! kill -0 "$pid" 2>/dev/null; then exit 0; fi
                ps -p "$pid" -o command= | grep -Fq "/usr/bin/perl $PWD/upload-fixture.pl"
                kill "$pid"
                for attempt in {1..30}; do
                    if ! kill -0 "$pid" 2>/dev/null; then exit 0; fi
                    sleep 0.1
                done
                exit 82
            ''', "Could not stop the tagged loopback upload mock")


def open_page(ui, app, host, page):
    ui.app = app
    command = (f"SHEEP_UPLOAD_MOCK_BASE=http://{host} "
               '/bin/bash "$HOME/SheepQA/runtime/guest.sh" sheep')
    ui.process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-" + page, name=page).click()
    ax.get_by_id("editor-nav-" + page, name=page + ", selected").wait_until_visible()
    return ax


def confirm(ax, title):
    return ax.get_by_id("instance-upload-confirm", name=title).wait_until_visible()


def exercise(ui, app):
    with mock_upload(ui, app, "screenshot_upload") as (base, host):
        guest_check(ui, base + f'''
            printf '%s' {shlex.quote(icon_data())} | /usr/bin/base64 -D > screenshots/first.png
            cp screenshots/first.png screenshots/second.png
            cp -R screenshots screenshot-baseline
        ''', "Could not create the synthetic screenshots")
        ax = open_page(ui, app, host, "Screenshots")
        upload = ax.get_by_id("instance-screenshots-upload", name="Upload Screenshots")
        upload.expect_disabled()
        first = ax.get_by_name("first.png")
        if not {"id", "AXPress"}.issubset(first.inspect()):
            raise AssertionError("Screenshot row lacks AXPress or an identifier.")
        first.click()
        first.expect_selected()
        print("Upload screenshot AX selection verified.", flush=True)
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        title = f"Upload the selected screenshot to {host}?"
        confirm(ax, title)
        ax.get_by_id("instance-upload-cancel", name="Cancel").click()
        guest_check(ui, base + "test ! -e upload-count", "Cancel reached the upload mock")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        field = ax.get_by_id("instance-content-filter")
        field.fill("second")
        ax.get_by_id("instance-upload-confirm").expect_absent()
        upload.expect_disabled()
        guest_check(ui, base + "test ! -e upload-count", "A changed selection reached the mock")
        field.fill("")
        first = ax.get_by_name("first.png")
        if not {"id", "AXPress"}.issubset(first.inspect()):
            raise AssertionError("Screenshot row lacks AXPress or an identifier.")
        first.click()
        first.expect_selected()
        print("Upload filter invalidated pending selection.", flush=True)
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        guest_check(ui, base + "printf 'synthetic change' >> screenshots/first.png",
                    "Could not stage the screenshot change after confirmation")
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id(
            "instance-upload-result", name="The selected files or upload service changed. Review the selection again."
        ).wait_until_visible()
        guest_check(ui, base + "test ! -e upload-count && cp screenshot-baseline/first.png screenshots/first.png",
                    "The changed screenshot reached the upload mock or the fixture could not be restored")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        uploaded = ax.get_by_id("instance-upload-result", name="Upload finished. Copied hosted links.")
        uploaded.wait_until_visible(20)
        print("Upload success status.", flush=True)
        guest_check(ui, base + f'''
            test "$(cat upload-count)" = image
            test "$(/usr/bin/pbpaste)" = http://{host}/hosted-image
        ''', "A single synthetic image and its clipboard link did not round trip")
        guest_check(ui, base + "touch force-upload-error", "Could not prepare the synthetic screenshot upload failure")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id(
            "instance-upload-result", name="The upload service did not return a valid hosted link."
        ).wait_until_visible(20)
        guest_check(ui, base + f'''
            test "$(wc -l < upload-count | tr -d ' ')" = 2
            test "$(/usr/bin/pbpaste)" = http://{host}/hosted-image
            rm -- force-upload-error
        ''', "A failed screenshot upload retried or changed the clipboard")
        ui.screen.mouseMove(20, 100)
        # OCR can split the extension from the name. Check the full AX row
        # before targeting the visible stem, then verify both selections.
        ax.get_by_name("second.png").wait_until_visible()
        position = ui.wait("second")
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
        print("Upload waiting for selected count.", flush=True)
        first.expect_selected()
        ax.get_by_name("second.png").expect_selected()
        print("Upload selected both synthetic rows using Shift-click.", flush=True)
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        title = f"Upload 2 screenshots to {host}?"
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        uploaded.wait_until_visible(20)
        print("Upload success status.", flush=True)
        guest_check(ui, base + f'''
            test "$(wc -l < upload-count | tr -d ' ')" = 5
            test "$(tail -1 upload-count)" = album
            test "$(/usr/bin/pbpaste)" = http://{host}/a/MockAlbum
            diff -qr screenshots screenshot-baseline >/dev/null
        ''', "The synthetic album, its hosted link, or screenshot persistence check failed")
        guest_check(ui, base + "touch force-album-error", "Could not prepare an album failure")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id("instance-upload-result", name="Some uploads failed. Copied the available hosted links.").wait_until_visible(20)
        guest_check(ui, base + f"""
            test "$(wc -l < upload-count | tr -d ' ')" = 8
            test "$(tail -1 upload-count)" = album
            test "$(/usr/bin/pbpaste)" = "$(printf 'http://{host}/hosted-image\nhttp://{host}/hosted-image')"
            diff -qr screenshots screenshot-baseline >/dev/null
        """, "Partial album failure did not preserve individual links and files")
        print("Upload partial album recovery verified.", flush=True)
        upload.click()
        confirm(ax, title)
        ax.get_by_id("instance-upload-cancel", name="Cancel").click()
        upload.wait_until_actionable()
        print("Upload backend still responsive.", flush=True)
        ui.stop(app, menu=False)
        print("Verified cancellation, changed-content rejection, failure without retry, a single upload, and a two-image album "
              "with local clipboard links.",
              flush=True)
