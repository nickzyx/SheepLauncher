#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-only
# Run only in Tart. Forward newline-delimited RPC in memory, substituting
# an empty account listing or a failed launch for the tagged instance. Never log messages.
use strict;
use IO::Select;
use IO::Socket::UNIX;
use JSON::PP;

umask 0077;
my ($socket, $front, $data, $root) = @ARGV;
my $runtime = "$ENV{HOME}/SheepQA/runtime";
my $tag = $ENV{QA_TAG};
my $action = $ENV{QA_RECOVERY};
die unless $socket eq '--socket' && $data eq '--data' && $root eq "$ENV{HOME}/SheepQA/sheep"
    && $action =~ /^(empty|signIn|reauthenticate)$/ && $tag =~ /^copy-check-[a-f0-9]{32}$/
    && -f "$root/instances/WoolSource/$tag" && -f "$runtime/../.guest-only";
my $back = "$front.backend";
my $pid = fork();
die unless defined $pid;
if (!$pid) {
    # The system interpreter may strip the library path on entry.
    $ENV{DYLD_FRAMEWORK_PATH} = $ENV{DYLD_LIBRARY_PATH} = "$runtime/lib";
    exec "$runtime/SheepLauncher.app/Contents/MacOS/sheep-backend", $socket, $back, $data, $root;
    die;
}
my $backend;
for (1..320) {
    $backend = IO::Socket::UNIX->new(Peer => $back);
    last if $backend;
    select undef, undef, undef, .025;
}
die unless $backend;
my $listener = IO::Socket::UNIX->new(Local => $front, Listen => 1) or die;
my $client = $listener->accept() or die;
close $listener;
my $readers = IO::Select->new($client, $backend);
my %pending;
my ($expected, $login, $cancel, $pending_login);
my $attempt = 0;

sub simulated_accounts {
    my ($request, $state) = @_;
    print $client encode_json({jsonrpc => '2.0', id => $request->{id}, result => {
        configured => JSON::PP::true, accounts => [], activeId => '', login => $state
    }}), "\n";
}

while (1) {
    for my $from ($readers->can_read()) {
        exit unless sysread($from, my $bytes, 65536);
        $pending{$from} .= $bytes;
        while ($pending{$from} =~ s/^([^\n]*\n)//) {
            my $line = $1;
            if ($from == $backend) {
                if (defined $cancel) {
                    my $reply = decode_json($line);
                    if (defined $reply->{id} && $reply->{id} eq $cancel) {
                        my $state = $reply->{result}{login};
                        die unless $state && $state->{id} eq $login && $state->{state} eq 'failed'
                            && $state->{status} eq 'Microsoft sign-in was cancelled.';
                        # A single empty fixture marker proves that the matching
                        # login was cancelled. No account or login ID is stored.
                        mkdir "$root/instances/WoolSource/cancelled-$tag" or die;
                        undef $cancel;
                    }
                }
                print $client $line;
                next;
            }
            my $request = decode_json($line);
            if ($request->{method} eq 'accounts.list' &&
                (($action eq 'empty' && !$attempt) || $pending_login)) {
                simulated_accounts($request, $pending_login);
                next;
            }
            if ($request->{method} eq 'accounts.login') {
                die if $pending_login || $request->{params}{loginId} eq $login;
                ++$attempt;
                my $target = $request->{params}{accountId};
                if ($action eq 'reauthenticate') {
                    die unless defined $expected && $target eq $expected;
                } else {
                    die if defined $target;
                }
                $login = $request->{params}{loginId};
                if ($action eq 'reauthenticate' && $attempt <= 2) {
                    # Exercise retry and fresh-code actions with a fabricated
                    # challenge, then let the final login reach Sheep.
                    if ($attempt == 1) {
                        simulated_accounts($request, {id => $login, state => 'failed', status => 'Synthetic failure'});
                    } else {
                        $pending_login = {id => $login, state => 'pending', status => 'Synthetic challenge',
                            url => 'https://www.microsoft.com/link', userCode => 'QA-ONLY', expiresIn => 180};
                        simulated_accounts($request, $pending_login);
                    }
                    next;
                }
            } elsif ($request->{method} eq 'accounts.cancel') {
                die unless defined $login && $login eq $request->{params}{loginId};
                if ($pending_login) {
                    undef $pending_login;
                    simulated_accounts($request, {id => $login, state => 'failed', status => 'Synthetic cancellation'});
                    next;
                }
                $cancel = $request->{id};
            }
            if ($request->{method} ne 'launch.start') {
                print $backend $line;
                next;
            }
            my $p = $request->{params};
            die if $action eq 'empty';
            die unless $p->{instanceId} eq 'WoolSource' && -f "$root/instances/WoolSource/$tag";
            my $recovery = {action => $action};
            if ($action eq 'reauthenticate') {
                die unless length $p->{accountId};
                $recovery->{accountId} = $expected = $p->{accountId};
            }
            my $id = $p->{launchId};
            print $client encode_json({jsonrpc => '2.0', id => $request->{id}, result => {launchId => $id}}), "\n";
            print $client encode_json({jsonrpc => '2.0', method => 'launch.event', params => {
                launchId => $id, type => 'exited', exitCode => 1,
                error => 'Synthetic launch account failure', accountRecovery => $recovery
            }}), "\n";
        }
    }
}
