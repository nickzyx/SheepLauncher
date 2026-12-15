# SPDX-License-Identifier: GPL-3.0-only
use strict;
use warnings;
use Digest::SHA;
use File::Find;
use JSON::PP;

# Run in the guest. Report fixed check labels and counts only.
my ($mode, $archive, $format, $name, $setup) = @ARGV;
sub require_check ($$) { die "$_[1]\n" unless $_[0] }

sub slurp {
    my ($path) = @_;
    require_check(-f $path && !-l $path, "expected regular metadata file");
    open my $fh, '<:raw', $path or die "could not read metadata\n";
    local $/;
    return <$fh>;
}

sub digest {
    my ($path, $size) = @_;
    require_check(-f $path && !-l $path, "expected regular game file");
    open my $fh, '<:raw', $path or die "could not read game file\n";
    return Digest::SHA->new($size)->addfile($fh)->hexdigest;
}

my %loaders = (
    forge => 'net.minecraftforge',
    neoforge => 'net.neoforged',
    fabric => 'net.fabricmc.fabric-loader',
    quilt => 'org.quiltmc.quilt-loader',
    liteloader => 'com.mumfrey.liteloader',
);
my %content_folders = map { $_ => 1 } qw(
    mods coremods nilmods config defaultconfigs kubejs scripts resourcepacks
    texturepacks shaderpacks saves datapacks fancymenu_data resources asm
);
my %excluded = map { $_ => 1 } qw(
    .ds_store .env .git .ssh accounts.json credentials.json devicecodes.json
    launcher_accounts.json launcher_profiles.json session.lock thumbs.db usercache.json
);
sub allowed {
    my ($path) = @_;
    my @parts = split '/', lc $path;
    return 0 if grep { $_ eq '.git' || $_ eq '.ssh' } @parts;
    return !$excluded{$parts[-1]} && $parts[-1] !~ /\A\.env\.|\.(?:pem|key)\z/;
}

sub member_data {
    my ($member, $hash_only) = @_;
    # Info-ZIP matches member arguments as patterns. Escape their metacharacters.
    $member =~ s/([?*\[\]])/[$1]/g;
    open my $stream, '-|', '/usr/bin/unzip', '-p', '--', $archive, $member
        or die "could not open ZIP member\n";
    binmode $stream;
    if ($hash_only) {
        my $sha = Digest::SHA->new(512)->addfile($stream)->hexdigest;
        close $stream or die "could not read ZIP member\n";
        return $sha;
    }
    my $size = read($stream, my $bytes, 16 * 1024 * 1024 + 1);
    require_check(defined $size && $size <= 16 * 1024 * 1024, "archive metadata exceeds inspection limit");
    close $stream or die "could not read ZIP metadata\n";
    return $bytes;
}

sub config_value {
    my ($config, $key) = @_;
    my @values = $config =~ /^\Q$key\E=([^\r\n]*)\r?$/gim;
    require_check(@values <= 1, "duplicate instance setting");
    return undef unless @values;
    my $value = $values[0];
    # Current instance settings use Qt INI quoting. The sample's original
    # command starts with a quoted variable and is not itself enclosed in quotes.
    $value =~ s/\A"(.*)"\z/$1/s;
    $value =~ s/\\(["\\])/$1/g;
    return $value;
}

my (%members, %metadata);
open my $catalog, '-|', '/usr/bin/unzip', '-Z', '-1', $archive or die "could not open ZIP directory\n";
while (my $member = <$catalog>) {
    chomp $member;
    my $path = $member;
    $path =~ s{\A(?:\./)+}{};
    next if $path eq '' || $path =~ m{/\z};
    require_check(!exists $members{$path}, "duplicate archive filename");
    $members{$path} = $member;
}
close $catalog or die "could not read ZIP directory\n";
for my $path (keys %members) {
    my $needed = ($format eq 'curseforge' && $path eq 'manifest.json')
                 || ($format eq 'modrinth' && $path eq 'modrinth.index.json')
                 || ($format eq 'instance' && $path =~ m{(?:\A|/)(?:instance\.cfg|mmc-pack\.json)\z});
    $metadata{$path} = member_data($members{$path}, 0) if $needed;
}

my ($refs, $bundled, $packwiz) = (0, 0, 'none');
my ($bootstrap, $setup_command);
my ($index, $manifest, $original_cfg);
my (%versions, %wanted, %embedded, @references);
if ($format eq 'curseforge') {
    $manifest = decode_json($metadata{'manifest.json'} // die "missing CurseForge manifest\n");
    require_check($manifest->{manifestType} eq 'minecraftModpack', "mismatched CurseForge format");
    @references = map {
        +{projectID => $_->{projectID}, fileID => $_->{fileID}, required => $_->{required}}
    } @{$manifest->{files}};
    $refs = scalar @references;
    $versions{'net.minecraft'} = $manifest->{minecraft}{version};
    for my $entry (@{$manifest->{minecraft}{modLoaders}}) {
        my ($loader, $version) = split '-', $entry->{id}, 2;
        require_check(exists $loaders{$loader}, "unknown CurseForge loader");
        $version =~ s/\A1\.20\.1-// if $loader eq 'neoforge' && $versions{'net.minecraft'} eq '1.20.1';
        $versions{$loaders{$loader}} = $version;
    }
    my $prefix = $manifest->{overrides} . '/';
    for my $path (keys %members) {
        next unless index($path, $prefix) == 0 && allowed($path);
        $wanted{substr($path, length($prefix))} = [$members{$path}];
    }
} elsif ($format eq 'modrinth') {
    my $index_name = 'modrinth.index.json';
    $index = decode_json($metadata{$index_name} // die "missing Modrinth index\n");
    require_check($index->{game} eq 'minecraft', "mismatched Modrinth format");
    $versions{'net.minecraft'} = $index->{dependencies}{minecraft};
    while (my ($loader, $version) = each %{$index->{dependencies}}) {
        next if $loader eq 'minecraft';
        $loader =~ s/-loader\z//;
        require_check(exists $loaders{$loader}, "unknown Modrinth loader");
        $versions{$loaders{$loader}} = $version;
    }
    for my $prefix ('overrides/', 'client-overrides/') {
        for my $path (keys %members) {
            next unless index($path, $prefix) == 0 && allowed($path);
            $embedded{substr($path, length($prefix))} = [$members{$path}];
        }
    }
    $bundled = grep { m{\Amods/} } keys %embedded;
    %wanted = %embedded;
    for my $file (@{$index->{files}}) {
        my $client = exists $file->{env} && keys %{$file->{env}} ? ($file->{env}{client} // 'unsupported') : 'required';
        next if $client eq 'unsupported';
        my $path = $file->{path};
        $path =~ s{\\}{/}g;
        $path .= '.disabled' if $client eq 'optional';
        $wanted{$path} = [undef, lc($file->{hashes}{sha512})];
        $refs++;
    }
} elsif ($format eq 'technic') {
    require_check(exists $members{'bin/version.json'} && !exists $members{'bin/modpack.jar'},
                  "expected the public Technic sample with standalone version metadata");
    my $version = decode_json(member_data($members{'bin/version.json'}, 0));
    require_check($version->{inheritsFrom} eq '1.21', "unexpected Technic Minecraft sample");
    require_check(grep($_->{name} eq 'net.fabricmc:fabric-loader:0.15.11', @{$version->{libraries}}),
                  "expected Fabric in the public Technic metadata");
    %versions = ('net.minecraft' => '1.21', 'net.fabricmc.fabric-loader' => '0.15.11');
    %wanted = map { $_ => [$members{$_}] }
              grep { allowed($_) && m{\A(?:bin/version\.json\z|mods/)} } keys %members;
    require_check(keys(%wanted) > 1, "expected bundled Technic mods");
} elsif ($format eq 'server') {
    require_check(!exists $members{'modrinth.index.json'}, "server archive includes a client modpack index");
    require_check(keys(%members) > 0, "empty server archive");
} else {
    my @roots = map { substr($_, 0, -length('instance.cfg')) }
                grep { m{(?:\A|/)instance\.cfg\z} } keys %metadata;
    @roots = grep { exists $metadata{$_ . 'mmc-pack.json'} } @roots;
    require_check(@roots == 1, "expected exactly one matching instance component profile");
    my $root = $roots[0];
    $original_cfg = $metadata{$root . 'instance.cfg'};
    my $profile = decode_json($metadata{$root . 'mmc-pack.json'});
    %versions = map { $_->{uid} => $_->{version} } @{$profile->{components}};
    for my $path (keys %members) {
        next unless index($path, $root) == 0 && allowed($path);
        my $relative = substr($path, length($root));
        next unless $relative =~ s{\A(?:minecraft|\.minecraft)/}{};
        if ($relative eq 'packwiz-installer-bootstrap.jar') {
            require_check(!defined $bootstrap, "duplicate Packwiz bootstrap");
            $bootstrap = $members{$path};
        }
        my ($folder, $rest) = split '/', $relative, 2;
        next unless ($content_folders{$folder} && defined $rest) || $relative eq 'options.txt'
                    || $relative =~ m{\Abin/(?:modpack\.jar|version\.json)\z};
        $wanted{$relative} = [$members{$path}];
    }
    require_check(defined $bootstrap, "expected a bundled Packwiz bootstrap");
    my $original_command = config_value($original_cfg, 'PreLaunchCommand') // '';
    my ($gui_arg, $scheme, $index_url) =
        $original_command =~ /\A"\$INST_JAVA" -jar (?:"\$INST_MC_DIR\/packwiz-installer-bootstrap\.jar"|packwiz-installer-bootstrap\.jar)( -g)? ((https?):\/\/[^\s]+)\z/
        ? ($1, $3, $2) : ();
    require_check(defined $index_url && (config_value($original_cfg, 'OverrideCommands') // '') eq 'true',
                  "expected a Packwiz command and index URL in the source instance");
    $packwiz = $scheme;
    $setup_command = '"$INST_JAVA" -jar packwiz-installer-bootstrap.jar' . ($gui_arg // '') . " $index_url";
    $wanted{'packwiz-installer-bootstrap.jar'} = [$bootstrap] if $setup eq 'approved';
}

if ($mode eq 'inspect') {
    print "$refs $bundled $packwiz\n";
    exit;
}
require_check($versions{'net.minecraft'}, "expected Minecraft version");
my $cfg = slurp("$name/instance.cfg");
require_check($cfg =~ /^name=\Q$name\E$/m, "persisted instance name differs");
if (defined $original_cfg) {
    my ($fresh) = $cfg =~ /^uuid=([0-9a-f]{32})$/im;
    my ($original) = $original_cfg =~ /^uuid=([^\r\n]+)$/im;
    require_check($fresh && (!defined $original || lc($fresh) ne lc($original)), "instance UUID was not regenerated");
    my $command = config_value($cfg, 'PreLaunchCommand') // '';
    my $override = config_value($cfg, 'OverrideCommands') // '';
    if ($setup eq 'approved') {
        require_check($command eq $setup_command, "persisted Packwiz command or arguments differ");
        require_check($override eq 'true', "Packwiz command override was not enabled");
    } else {
        require_check($command eq '' && $override !~ /\A(?:true|1)\z/i, "unapproved Packwiz command was retained");
    }
    require_check($cfg !~ /^(?:PreLoadCommand|PostExitCommand|WrapperCommand|JvmArgs|JavaPath)=.+$/im,
                  "unsafe additional launch settings were retained");
    require_check($cfg !~ /^(?:OverrideJavaArgs|OverrideJavaLocation)=(?:true|1)$/im,
                  "unsafe Java settings overrides were retained");
}
my $profile = decode_json(slurp("$name/mmc-pack.json"));
my %actual = map { $_->{uid} => $_->{version} } @{$profile->{components}};
if (defined $original_cfg || $format eq 'technic') {
    require_check(keys(%actual) == keys(%versions), "unexpected persisted instance components");
}
for my $uid (keys %versions) {
    require_check(exists $actual{$uid} && ($actual{$uid} // '') eq ($versions{$uid} // ''), "persisted component version differs");
}
if ($manifest) {
    my $references_file = "$name/curseforge-files.json";
    if (@references) {
        my $saved = decode_json(slurp($references_file));
        my $json = JSON::PP->new->canonical;
        require_check($json->encode($saved) eq $json->encode(\@references), "saved CurseForge references differ");
    } else {
        require_check(!-e $references_file && !-l $references_file, "unexpected CurseForge references");
    }
}
if ($index) {
    require_check(digest("$name/mrpack/modrinth.index.json", 512) eq member_data($members{'modrinth.index.json'}, 1),
                  "persisted Modrinth index differs");
}
my @games = grep { -d $_ && !-l $_ } "$name/minecraft", "$name/.minecraft";
require_check(@games == 1, "expected a single imported game folder");
my $game = $games[0];
my %found;
find({no_chdir => 1, wanted => sub {
    require_check(!-l $_, "unexpected link in imported game data");
    my $path = substr($_, length($game) + 1);
    if ($index && $path eq 'mods/.index' && -d $_) {
        $File::Find::prune = 1;
        return;
    }
    return if -d $_;
    require_check(exists $wanted{$path}, "unexpected game file");
    my ($member, $hash) = @{$wanted{$path}};
    $hash = member_data($member, 1) if defined $member;
    require_check(digest($_, 512) eq $hash, "persisted game file differs from archive");
    $found{$path} = 1;
}}, $game);
require_check(keys(%found) == keys(%wanted), "expected game file was missing after restart");
print "matched ", scalar(keys %versions), " components and ", scalar(keys %found),
      " game files; ", $refs, " manifest references";
print "; verified Packwiz bootstrap digest and command" if $setup eq 'approved';
print "; verified Packwiz bootstrap and command were omitted" if $setup eq 'skipped';
print "\n";
