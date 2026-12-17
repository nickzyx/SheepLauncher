# SPDX-License-Identifier: GPL-3.0-only
"""Download public catalog packs in Sheep, with separately opted-in launch checks."""
from contextlib import contextmanager
import subprocess
import time
import uuid

from ax import AXError

from ..workspace import open_creation
from .archives import action, checked, import_file
from .pack_prompts import default_optional


CANDIDATES = {
    "modrinth": [("#fabulously-optimized", "Fabulously Optimized"), ("#sop", "Simply Optimized")],
    "atlauncher": [("Lithium", "Lithium"), ("FilmPack", "FilmPack"), ("3RD LIFE", "3RD LIFE")],
    "ftb": [("FTB Unstable 1.20: Fabric", "FTB Unstable 1.20: Fabric"), ("FTB Chocolate", "FTB Chocolate"), ("YogCraft Modpack", "YogCraft Modpack")],
    "technic": [("#tekkit-2", "Tekkit 2"), ("#tekkitmain", "Tekkit")],
}
LABEL = {"modrinth":"Modrinth", "atlauncher":"ATLauncher", "ftb":"FTB", "technic":"Technic"}


def guest(ui, base, command, step, timeout=180):
    try:
        return ui.shell(base + command, timeout=timeout)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"{step} (guest status {error.returncode})") from None
    except subprocess.TimeoutExpired:
        raise TimeoutError(step + " timed out") from None


@contextmanager
def sample(ui, app, provider):
    key = "wool" + uuid.uuid4().hex[:12]
    base = f"key={key}\nprovider={provider}\n" + r'''
        set -euo pipefail
        umask 077
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only
        dir=/tmp/$key
        archive="$HOME/$key.zip"
        dst="${key}copy"
    '''
    guest(ui,base,r'''
        for item in "$key" "$dst" "$archive" "$dir"; do [[ ! -e "$item" && ! -L "$item" ]]; done
        mkdir "$dir"
        touch "$dir/$key"
        touch "$dir/prior-icons"
        if [[ "$provider" == modrinth && -d ../icons ]]; then
            find ../icons -name 'Modrinth-*.png' -type f > "$dir/prior-icons"
        fi
    ''',"Guard new catalog paths")
    try:
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("pane/0/library").wait_until_visible(60)
        yield ax, base, key
    finally:
        if ui.process and ui.process.poll() is None:
            ui.key("esc")
            ui.stop(app, menu=False)
        if getattr(ui, "import_launch_fixture", None):
            from .import_launch import LaunchBlocked
            raise LaunchBlocked("Could not confirm shutdown. Preserved the imported fixture.")
        guest(ui, base, r'''
            [[ -d "$dir" && ! -L "$dir" && -f "$dir/$key" ]]
            if [[ -e "$archive" || -L "$archive" ]]; then
                [[ -f "$archive" && ! -L "$archive" ]]
                unzip -p "$archive" instance.cfg | grep -Fxq "name=$key"
                rm -- "$archive"
            fi
            for item in "$key" "$dst"; do
                if [[ -e "$item" || -L "$item" ]]; then
                    [[ -d "$item" && ! -L "$item" && ! -L "$item/instance.cfg" ]]
                    grep -Fxq "name=$item" "$item/instance.cfg"
                    if [[ "$provider" == modrinth && "$item" == "$key" ]]; then
                        icon=$(sed -n 's/^iconKey=//p' "$item/instance.cfg")
                        file="../icons/$icon.png"
                        if echo "$icon" | grep -Eq '^Modrinth-[a-f0-9]{16}$' && [[ -f "$file" && ! -L "$file" && -r "$dir/prior-icons" ]] &&
                            ! grep -Fxq "$file" "$dir/prior-icons"; then
                            rm -- "$file"
                        fi
                    fi
                    rm -rf -- "$item"
                fi
            done
            rm -rf -- "$dir"
            sync
        ''',"Could not confirm disposable catalog instance cleanup")


def present(locator):
    try:
        locator.wait_until_visible(0)
        return True
    except AXError as e:
        if e.reason in ("missing", "window", "starting"):
            return False
        raise


def wait_done(ui, ax, key, error, stage, timeout, *, optional_provider=None, reject_prompt=False, name=None):
    deadline = time.monotonic() + timeout
    update = time.monotonic() + 45
    while time.monotonic() < deadline:
        if present(ax.get_by_id(key, name=name)):
            return
        if (optional_provider or reject_prompt) and present(ax.get_by_id("pack-prompt")):
            if reject_prompt:
                raise RuntimeError(stage + " opened an unexpected pack prompt")
            default_optional(ax, optional_provider)
            optional_provider = None
        if present(ax.get_by_id(error)):
            # Only print known categories, never arbitrary pack messages, paths or links.
            words = " ".join(w.lower() for w, _, _ in ui.words())
            kinds = [w for w in ("failed", "download", "request", "invalid", "blocked", "unsupported",
                                  "network", "custom launcher", "components", "resolution", "permission",
                                  "not found", "unavailable", "forbidden", "timeout", "metadata", "manifest",
                                  "resolve", "optional", "version", "hash", "unknown", "review", "error",
                                  "rate limit", "429", "403", "404", "500", "502", "503") if w in words]
            raise RuntimeError(stage + " alert " + ", ".join(kinds))
        if time.monotonic() > update:
            print("Still waiting for " + stage, flush=True)
            update += 45
        time.sleep(.8)
    raise TimeoutError(stage + " timed out")


def submit_install(ax, key, provider, query, title, *, version_name=None):
    print(f"Catalog {provider} query {query} target {title}", flush=True)
    panel = open_creation(ax)
    confirm = panel.get_by_id("confirm-dialog", name="Create Instance")
    confirm.wait_until_actionable(60)
    source = "creation-source/" + provider
    action(panel, source, LABEL[provider]).click()
    panel.get_by_id(source, name=LABEL[provider]+", selected").wait_until_visible()
    search = panel.get_by_id("pack-query", name="Search modpacks").wait_until_visible()
    confirm.expect_disabled()
    search.fill(query)
    result = panel.get_by_id("pack-result/0", name=title)
    result.wait_until_actionable(28)
    if not {"AXButton","AXPress","id"}.issubset(result.inspect()):
        raise AssertionError("Missing actionable project result")
    result.click()
    panel.get_by_id("pack-project-name", name=title).wait_until_visible()
    confirm.wait_until_actionable(60)
    if provider == "modrinth" and query == "#Jkb29YJU":
        print("Checking catalog artwork selection", flush=True)
        preview = panel.get_by_id("creation-icon-open", name="Instance icon: Modrinth artwork")
        preview.click()
        focused = panel.within(None)
        focused.get_by_id("creation-icon-choices").wait_until_visible()
        print("Catalog icon menu opened", flush=True)
        artwork = focused.get_by_id("creation-icon-modrinth")
        artwork.expect_checked()
        print("Modrinth artwork selected by default", flush=True)
        grass = focused.get_by_id("creation-icon-default")
        grass.click()
        grass.expect_checked()
        print("Grass artwork selection verified", flush=True)
        artwork.click()
        artwork.expect_checked()
        focused.get_by_id("creation-icon-use").click()
        preview.wait_until_visible()
    version = panel.get_by_id("pack-version/0", name=version_name)
    if provider == "technic":
        build = {"#tekkit-2":"1.2.6", "#tekkitmain":"1.2.9i"}[query]
        version = panel.get_by_id("pack-version/0", name=build + "  ·  Recommended")
        version.wait_until_actionable()
        print(f"Technic Solder {query} version {build} verified via AX", flush=True)
    version.wait_until_actionable()
    print("Checking first catalog version selection", flush=True)
    version.click()
    version.expect_checked()
    if not {"AXRadioButton","AXPress","id"}.issubset(version.inspect()):
        raise AssertionError("Missing pack version AX selection")
    panel.get_by_id("creation-instance-name").fill(key)
    print("Catalog project and first version selected, submitting download", flush=True)
    confirm.click()
    return panel, confirm


def install(ui, ax, key, provider, query, title):
    _, confirm = submit_install(ax, key, provider, query, title)
    if present(confirm) and not present(ax.get_by_id("creation-error")):
        try:
            confirm.expect_disabled()
        except AXError as error:
            if error.reason != "missing" or not present(ax.get_by_id("pack-prompt")):
                raise
    optional_provider = provider if provider in ("modrinth", "atlauncher") else None
    wait_done(ui, ax, "instance/"+key, "creation-error", "pack installation", 650,
              optional_provider=optional_provider)
    ax.get_by_id("instance/"+key).click()
    ax.get_by_id("instance-sidebar", name="Selected instance: "+key).wait_until_visible()


COBBLEVERSE_CONTENTS = r"""
    /usr/bin/perl - "$key" <<'PERL'
use strict;
use warnings;
use Digest::SHA;
use JSON::PP;

sub open_file {
    my ($path) = @_;
    my @parts = split m{/}, $path, -1;
    my $current = "";
    for my $part (@parts) {
        die if $part eq "" || $part eq "." || $part eq "..";
        $current .= length($current) ? "/$part" : $part;
        die if -l $current;
    }
    die unless -f $path;
    open my $file, '<:raw', $path or die;
    return $file;
}

sub read_json {
    my $file = open_file($_[0]);
    local $/;
    return decode_json(<$file>);
}

my ($instance) = @ARGV;
my $profile = read_json("$instance/mmc-pack.json");
my %components = map { $_->{uid} => $_->{version} } @{$profile->{components}};
die unless ($components{"net.minecraft"} // "") eq "1.21.1"
    && ($components{"net.fabricmc.fabric-loader"} // "") eq "0.19.5";

my $game = -d "$instance/minecraft" ? "$instance/minecraft" : "$instance/.minecraft";
my $bundle = "mods/cobblemon-battle-positions-1.1.3.jar";
my $bundled_hash = Digest::SHA->new(256)->addfile(open_file("$game/$bundle"))->hexdigest;
die unless $bundled_hash eq "d76bbd753763dde4a552d1a86b8bc6ceee9abcb00fa1bd29b6c2e389079437ed";
my $overrides = open_file("$instance/mrpack/overrides.txt");
die unless grep { chomp; $_ eq $bundle } <$overrides>;

my $index = read_json("$instance/mrpack/modrinth.index.json");
my ($checked, $mods) = (0, 0);
for my $entry (@{$index->{files}}) {
    my $path = $entry->{path};
    $path =~ tr{\\}{/};
    die if $path eq $bundle;
    my $env = $entry->{env} // {};
    my $client = %$env ? ($env->{client} // "unsupported") : "required";
    next if $client eq "unsupported";
    $path .= ".disabled" if $client eq "optional";
    my $expected = $entry->{hashes}->{sha512};
    die unless $expected =~ /\A[0-9a-f]{128}\z/i;
    my $actual = Digest::SHA->new(512)->addfile(open_file("$game/$path"))->hexdigest;
    die unless $actual eq lc $expected;
    ++$checked;
    ++$mods if $path =~ m{^mods/.+\.jar$}i;
}
die unless $mods;
print "Minecraft 1.21.1 and Fabric 0.19.5 persisted. Bundled mod SHA-256 and $checked indexed file SHA-512 checks matched.";
PERL
"""


def cobbleverse(ui, app):
    with sample(ui, app, "modrinth") as (ax, base, key):
        install(ui, ax, key, "modrinth", "#Jkb29YJU", "COBBLEVERSE - Pokemon Adventure [Cobblemon]")
        ui.stop(app, menu=False)
        ui.launch(app)
        ax.get_by_id(f"instance/{key}").click(55)
        ax.get_by_id("instance-sidebar", name=f"Selected instance: {key}").wait_until_visible()
        ui.stop(app, menu=False)
        guest(ui, base, r'''
            [[ -d "$key" && ! -L "$key" && -f "$key/instance.cfg" && ! -L "$key/instance.cfg" ]]
            grep -Fxq "name=$key" "$key/instance.cfg"
            grep -Fxq 'ManagedPackType=modrinth' "$key/instance.cfg"
            grep -Fxq 'ManagedPackID=Jkb29YJU' "$key/instance.cfg"
            icon=$(sed -n 's/^iconKey=//p' "$key/instance.cfg")
            echo "$icon" | grep -Eq '^Modrinth-[a-f0-9]{16}$'
            [[ -s "../icons/$icon.png" && ! -L "../icons/$icon.png" ]]
            sips -g format "../icons/$icon.png" | grep -q 'format: png'
        ''', "Verify persisted Modrinth project and disposable instance name")
        guest(ui, base, r'''
            grep -Fxq 'ManagedPackVersionID=3H4vNHWe' "$key/instance.cfg"
        ''', "COBBLEVERSE catalog fixture changed or the version ID failed to persist. Expected first version 1.8.1 (3H4vNHWe)")
        print(guest(ui, base, COBBLEVERSE_CONTENTS,
                    "Verify persisted Minecraft and Fabric versions, bundled mod, and indexed downloads"), flush=True)


COMPARE = r"""
    /usr/bin/perl - "$key" "$dir/zip" "$dst" "$provider" <<'PERL'
use strict;
use warnings;
use File::Find;
use Digest::SHA;
use JSON::PP;
my ($src,$zip,$copy,$provider)=@ARGV;
sub text {
    open my $fh, '<', $_[0] or die;
    local $/;
    return <$fh>;
}
sub components {
    my $profile=decode_json(text("$_[0]/mmc-pack.json"));
    my @parts;
    for my $c (@{$profile->{components}}) {
        my $id=$c->{uid};
        my $v=$c->{version} // "";
        die unless $id =~ /\A[a-z0-9_.-]+\z/i && $v =~ /\A[a-z0-9_.+-]*\z/i;
        push @parts,"$id=$v";
    }
    return join(" ",sort @parts);
}
sub cfg {
    my $s=text("$_[0]/instance.cfg");
    my %result=$s =~ /^([A-Za-z0-9]+)=(.*)$/mg;
    return \%result;
}
my $a=cfg($src);
my $b=cfg($copy);
my $c=cfg($zip);
die unless $a->{name} eq $src && $b->{name} eq $copy && $c->{name} eq $src;
die unless $a->{uuid} && $b->{uuid} && $a->{uuid} ne $b->{uuid} && !$c->{uuid};
for my $field (qw(ManagedPackID ManagedPackType ManagedPackVersionID ManagedPackURL)) {
    die if $c->{$field} || $b->{$field};
}
if ($provider ne 'technic') {
    die unless $a->{ManagedPackType} eq $provider && $a->{ManagedPackID} && $a->{ManagedPackVersionID};
}
for my $field (qw(ManagedPackName ManagedPackID ManagedPackVersionName ManagedPackVersionID)){
    my $v=$a->{$field} // "";
    print "$field=$v " if $v =~ /\A[A-Za-z0-9 ._+()\[\]-]{1,90}\z/;
}
my $profile=components($src);
die unless $profile =~ /net.minecraft=\S+/ && $profile eq components($zip) && $profile eq components($copy);
print "components: $profile\n";
sub inventory {
    my ($root,$source)=@_;
    my $game=(-d "$root/minecraft") ? "$root/minecraft" : "$root/.minecraft";
    die unless -d $game;
    my (%files,%counts);
    find({no_chdir=>1,wanted=>sub {
        die if -l $_;
        return unless -f $_;
        my $path=substr($_,length($game)+1);
        my ($folder)=split m{/},$path;
        # Hash every game file, including content outside previously supported categories.
        # Never forward file or folder names except fixed public-pack category labels.
        $folder = "other" unless $folder =~ /\A(?:mods|coremods|nilmods|config|defaultconfigs|kubejs|
            scripts|resourcepacks|texturepacks|shaderpacks|datapacks|resources|fancymenu_data|asm|bin|options\.txt)\z/x;
        open my $fh,'<',$_ or die;
        binmode $fh;
        $files{$path}=Digest::SHA->new(256)->addfile($fh)->hexdigest;
        $counts{$folder}++;
    }},$game);
    if($source) {
        print "Source game files: ",join(" ",map {"$_=$counts{$_}"} sort keys %counts),"\n";
    }
    return \%files;
}
my $files=inventory($src,1);
die unless grep {m{^(?:mods|coremods|nilmods)/.*\.jar$}i} keys %$files;
if ($provider eq "technic") {
    die unless exists $files->{"asm/hammercore.xml"} && exists $files->{"bin/modpack.jar"};
}
if ($provider eq "ftb") {
    for my $dir (qw(datapacks resources fancymenu_data)) {
        die unless grep {index($_,"$dir/") == 0} keys %$files;
    }
}
if ($provider eq "atlauncher" && $a->{ManagedPackID} eq "Lithium") {
    die unless exists $files->{"options.txt"};
}
for my $root ($zip,$copy) {
    my $dest=inventory($root,0);
    die unless scalar(keys %$dest) == scalar(keys %$files);
    for my $path (keys %$files) {
        die unless defined $dest->{$path} && $dest->{$path} eq $files->{$path};
    }
}
print "SHA-256 matched ",scalar(keys %$files)," game files across source, ZIP, and restarted import (none omitted)";
PERL
"""


def roundtrip(ui, app, ax, base, key, provider):
    print("Real instance installed, opening ZIP export", flush=True)
    action(ax, "sidebar-export-instance", "Export Instance…").click()
    ax.get_by_id("export-instance-dialog", name="Export Instance: "+key).wait_until_visible()
    dialog = ax.within("export-instance-dialog")
    for suffix in ("mods","config","resource-packs","shader-packs","saves"):
        checked(dialog.get_by_id("export-instance-"+suffix), suffix != "saves")
    checked(action(dialog,"export-instance-pack-data","Modpack data","AXCheckBox"), True)
    options = action(dialog,"export-instance-game-options","Game options","AXCheckBox")
    checked(options, False)
    if provider == "atlauncher":
        options.click()
        options.expect_checked()
        print("Opted into Game options for ATLauncher", flush=True)
    action(dialog,"export-instance-confirm","Save ZIP…").click()
    ax.get_by_role("AXButton",name="Save").click()
    ax.get_by_id("export-instance-dialog").expect_absent(240)
    guest(ui,base,r'''
        [[ -s "$archive" && ! -L "$archive" && -d "$key" && ! -L "$key" ]]
        unzip -p "$archive" instance.cfg | grep -Fxq "name=$key"
        mv -n "$archive" "$dir/$dst.zip"
        mkdir "$dir/zip"
        ditto -x -k "$dir/$dst.zip" "$dir/zip"
    ''',"Inspecting exported archive")
    print("Exported archive unpacked, reimporting separately", flush=True)
    import_file(ui, ax, f"/tmp/{key}/{key}copy.zip")
    wait_done(ui,ax,"instance/"+key+"copy","creation-error","ZIP reimport",240)
    ui.stop(app, menu=False)
    ui.launch(app)
    for item in (key,key+"copy"):
        ax.get_by_id("instance/"+item).click(55)
        ax.get_by_id("instance-sidebar",name="Selected instance: "+item).wait_until_visible()
    ui.stop(app,menu=False)
    print(guest(ui,base,COMPARE,"Compare identities, managed metadata, components and selected SHA-256 hashes"), flush=True)


def exercise(ui, app, *, provider, after_import=None):
    for i, (query,title) in enumerate(CANDIDATES[provider]):
        with sample(ui,app,provider) as (ax,base,key):
            try:
                install(ui,ax,key,provider,query,title)
            except (AXError,RuntimeError,TimeoutError) as exc:
                print(f"{provider} attempt for {title}: {exc}", flush=True)
                failed_before_install = guest(ui,base,'if [[ ! -e "$key" && ! -L "$key" ]]; then echo absent; fi',
                                              "Check failed candidate did not commit")
                if (failed_before_install != "absent" or i+1 == len(CANDIDATES[provider])
                        or "timed out" in str(exc) or "rate limit" in str(exc)):
                    raise
                continue
            # Once an instance exists, never hide export or persistence failures with a retry.
            roundtrip(ui,app,ax,base,key,provider)
            if after_import:
                after_import(ui, app, key + "copy")
            return
