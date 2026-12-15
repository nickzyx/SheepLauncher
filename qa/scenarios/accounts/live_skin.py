# SPDX-License-Identifier: GPL-3.0-only
"""Explicitly authorized live skin apply, reset, and restoration."""
import base64
import os
import struct
import subprocess
import time
import zlib

from ax import AXError

from . import verify_profiles
from .launch_account import stop
from .skins import APPEARANCE, button, fixture, guest, open_skins, prompt, role, skin_item


PIXELS = r'''
ObjC.import('Foundation');
ObjC.import('ImageIO');
ObjC.import('CoreGraphics');
function run(argv) {
    const source = $.CGImageSourceCreateWithURL($.NSURL.fileURLWithPath(argv[0]), null);
    const image = $.CGImageSourceCreateImageAtIndex(source, 0, null);
    const width = Number($.CGImageGetWidth(image));
    const height = Number($.CGImageGetHeight(image));
    if (width !== 64 || (height !== 32 && height !== 64)) throw Error('Invalid skin size');
    const space = $.CGColorSpaceCreateWithName($.kCGColorSpaceSRGB);
    const context = $.CGBitmapContextCreate(null, width, height, 8, width * 4, space, 1);
    $.CGContextSetBlendMode(context, 17);
    $.CGContextDrawImage(context, $.CGRectMake(0, 0, width, height), image);
    const data = $.NSMutableData.data;
    const destination = $.CGImageDestinationCreateWithData(data, $('public.png'), 1, null);
    $.CGImageDestinationAddImage(destination, $.CGBitmapContextCreateImage(context), null);
    if (!$.CGImageDestinationFinalize(destination)) throw Error('Could not normalize PNG');
    return ObjC.unwrap(data.base64EncodedStringWithOptions(0));
}
'''

RECOVERY = r'''
    backup=.qa-live-skin-recovery
    restore="$skins/wool-$tag-original.png"
    restore_name="wool-$tag-original"
    owned_backup() {
        test -d "$backup" && test ! -L "$backup" && test -f "$backup/owner" &&
            test ! -L "$backup/owner" && test "$(cat "$backup/owner")" = "$tag"
    }
    field() { plutil -extract "accounts.$active.profile.$1" raw "$account" 2>/dev/null; }
    pixels() {
        local normalized
        normalized=$(/usr/bin/osascript -l JavaScript "$PWD/$guard/pixels.js" "$PWD/$1") || return 67
        test -n "$normalized" || return 67
        printf '%s' "$normalized" | shasum -a 256
    }
    identity() {
        /usr/bin/perl -MJSON::PP -e '
            local $/;
            my $salt = shift;
            my $rows = decode_json(<>)->{accounts};
            die unless ref($rows) eq "ARRAY";
            my @active = grep { $_->{active} } @$rows;
            die unless @active == 1 && $active[0]->{type} eq "MSA";
            print $salt, "\n", ($active[0]->{profile}{cape} // ""), "\n";
            for my $row (@$rows) {
                my $id = $row->{profile}{id};
                die unless defined($id) && $id =~ /\A[0-9a-fA-F]{32}\z/;
                print lc($id), " ", ($row->{active} ? 1 : 0), "\n";
            }
        ' "$tag" "$account" | shasum -a 256
    }
    current_pixels() {
        field skin.data | base64 -D > "$guard/current.png" || return 67
        pixels "$guard/current.png"
    }
    is_default() {
        local id url variant
        id=$(field skin.id) && url=$(field skin.url) && variant=$(field skin.variant) || return 67
        test -z "$id" && test -z "$url" && test -z "$variant" && ! field skin.data >/dev/null
    }
    bundled_default() {
        local suffix current sample
        case "$(field skin.variant)" in
            CLASSIC) suffix=Classic ;;
            SLIM) suffix=Slim ;;
            *) exit 67 ;;
        esac
        current=$(current_pixels) || exit 67
        for sample in runtime/default-skins/*_"$suffix".png; do
            local reference
            reference=$(pixels "$sample") || exit 67
            if test "$current" = "$reference"; then return 0; fi
        done
        return 1
    }
    # Query only the public profile endpoint, with no credentials, to
    # distinguish an actual default from a stale skin left in local storage.
    public_skin() {
        local profile query=""
        case "${1:-}" in
            reset) query="?unsigned=false" ;;
            restore) query="?unsigned=true" ;;
        esac
        profile=$(field id)
        [[ "$profile" =~ ^[0-9a-fA-F]{32}$ ]] || return 67
        printf 'url = "https://sessionserver.mojang.com/session/minecraft/profile/%s%s"\n' "$profile" "$query" |
        /usr/bin/curl -q -fsS --max-time 8 --proto '=https' --config - |
        /usr/bin/perl -MJSON::PP -MMIME::Base64 -e '
            open my $input, "<&=3" or die;
            my $expected = <$input>;
            chomp $expected;
            local $/;
            my $p = decode_json(<>);
            die unless lc($p->{id} // "") eq lc($expected);
            my @props = grep { $_->{name} eq "textures" } @{$p->{properties}};
            die unless @props == 1;
            my $payload = decode_json(decode_base64($props[0]->{value}));
            die unless lc($payload->{profileId} // "") eq lc($expected);
            if ($ENV{MIN_TIMESTAMP}) {
                die unless ($payload->{timestamp} // "") =~ /\A[0-9]+\z/;
                if ($payload->{timestamp} < $ENV{MIN_TIMESTAMP}) {
                    print "cached";
                    exit;
                }
            }
            my $textures = $payload->{textures};
            die unless ref($textures) eq "HASH";
            if (exists $textures->{SKIN}) {
                my $url = $textures->{SKIN}{url};
                die unless $url =~ s{\Ahttps?://textures\.minecraft\.net/texture/([a-fA-F0-9]{1,64})\z}{https://textures.minecraft.net/texture/$1};
                my $model = uc($textures->{SKIN}{metadata}{model} // "classic");
                die unless $model eq "CLASSIC" || $model eq "SLIM";
                print "$model $url";
            }
        ' 3<<<"$profile"
    }
'''

CLEAN = r'''
    owned_backup
    if ! absent "$restore"; then
        test -f "$restore" && test ! -L "$restore" &&
            test -f "$backup/skin.png" && test ! -L "$backup/skin.png" &&
            cmp -s "$restore" "$backup/skin.png" || exit 68
        rm -- "$restore"
    fi
    rm -f -- "$guard/current.png" "$guard/fresh" "$guard/pixels.js" "$guard/test-pixels" "$guard/reset-pixels"
'''

CHECKS = {
    "applied": r'''
        test "$(field skin.variant)" = SLIM
        current_pixels | cmp -s - "$guard/test-pixels"
    ''',
    "reset": r'''
        if ! is_default; then
            current_pixels > "$guard/reset-pixels"
            if cmp -s "$guard/reset-pixels" "$guard/test-pixels"; then exit 67; fi
        fi
    ''',
    "restored": r'''
        model=$(cat "$backup/model")
        if [[ "$model" == default ]]; then
            if ! is_default; then
                test -f "$backup/default-pixels"
                test "$(field skin.variant)" = "$(cat "$backup/default-model")"
                current_pixels | cmp -s - "$backup/default-pixels"
            fi
        else
            test "$(field skin.variant)" = "$model"
            current_pixels | cmp -s - "$backup/pixels"
        fi
    ''',
}


def opaque_png():
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data)))

    rows = b"".join(b"\0" + b"".join(
        bytes((35 + 170 * ((x // 8 + y // 8) % 2), 67 + x, 95 + y, 255))
        for x in range(64)) for y in range(64))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 64, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def watch_state(ui, base, state):
    verify_profiles(ui)
    guest(ui, base + 'owned_backup\nidentity | cmp -s - "$backup/identity"\n' + CHECKS[state],
          f"Could not verify {state} appearance with the original default, order, and cape.")


def verify_remote_appearance(ui, base, *, default, changed_at, phase):
    # Ask for the alternate session response after changes so we do not reuse
    # the original lookup. An explicit default must match a bundled model and
    # all its pixels, as well as the authenticated account's current texture.
    comparison = r'''
        test -n "$remote" && test "$remote" = "$(field skin.variant) $(field skin.url)"
    '''
    if default:
        comparison = r'''
            if test -z "$remote"; then
                printf verified
            elif test "$remote" = "$(field skin.variant) $(field skin.url)"; then
                if bundled_default; then printf verified; fi
            fi
        '''
    else:
        comparison = "if " + comparison.strip() + "; then printf verified; fi"
    query = f'export MIN_TIMESTAMP={changed_at}\nremote=$(public_skin {phase})\n'
    deadline = time.monotonic() + 90
    while True:
        result = guest(ui, base + query + comparison,
                       "Could not check the public Minecraft appearance.")
        if result == "verified":
            return
        if time.monotonic() >= deadline:
            raise AssertionError("The public Minecraft appearance did not match the expected state.")
        time.sleep(5)


def pick(ax, name, model):
    item = skin_item(ax, name)
    item.click()
    item.expect_checked()
    label = "Slim" if model == "SLIM" else "Classic"
    role(ax.get_by_id("skin-" + label.lower(), name=label),
         "AXRadioButton", "id", "AXPress").expect_checked()


def confirmation(ax, reset):
    if reset:
        return prompt(ax, "skin-reset", "Reset skin", "Reset skin", "Reset skin")
    return prompt(ax, "skin-apply", "Apply", "Apply skin", "Apply")


def completed(ax, reset):
    message = "Profile skin reset." if reset else "Skin applied."
    ax.get_by_id("accounts-status", name=message).wait_until_visible(120)


def dismiss_pending_prompt(ax):
    pending = ax.get_by_id("skin-prompt")
    try:
        pending.wait_until_visible(0)
    except AXError as error:
        if error.reason != "missing":
            raise
    else:
        button(ax.within("skin-prompt"), "skin-cancel", "Cancel").click()
        pending.expect_absent()


def prepare_appearance(ui, script):
    # Return only fixed stage descriptions on failure, never account data or command output.
    stages = {
        71: "refresh persistence",
        72: "original profile comparison",
        73: "public texture lookup",
        74: "public and local texture agreement",
        75: "skin model",
        76: "original skin data",
        77: "original pixel comparison",
        78: "restoration fixture",
        79: "synthetic pixel comparison",
        80: "ambiguous original default texture",
    }
    try:
        return ui.shell(script, timeout=35)
    except subprocess.CalledProcessError as error:
        stage = stages.get(error.returncode, "fixture setup")
        raise RuntimeError(f"Live skin preflight stopped at {stage}.") from None
    except subprocess.TimeoutExpired:
        raise RuntimeError("Live skin preflight timed out.") from None


def exercise(ui, app):
    if app != "sheep" or os.getenv("SHEEP_QA_LIVE_SKIN") != "1" or not getattr(ui, "_default_profile_guard", None):
        raise RuntimeError("Live skin changes require an explicitly authorized signed-in run.")

    try:
        return run_live_check(ui)
    finally:
        guest(ui, 'sync', "Could not flush guest fixture cleanup.")


def run_live_check(ui):
    reset_failure = None
    with fixture(ui) as (base, synthetic, _, _):
        fixture_script = base
        base += RECOVERY + APPEARANCE
        guest(ui, base + 'absent "$restore"', "Cannot establish a safe profile and recovery path.")
        guest(ui, fixture_script + r'''
            backup=.qa-live-skin-recovery
            mkdir "$backup"
            (set -C; printf '%s' "$tag" > "$backup/owner")
        ''', "Cannot reserve the guest recovery directory. Check for an earlier backup.")
        may_have_changed = False
        restored = False
        try:
            ax = open_skins(ui)
            guest(ui, base + 'touch "$guard/fresh"', "Could not mark the refresh baseline.")
            button(ax, "refresh-account", "Refresh Account").click()
            ax.get_by_id("refresh-account", name="Refresh Account").wait_until_actionable(120)
            ax.get_by_id("accounts-status").expect_absent(30)
            verify_profiles(ui)
            payload = base64.b64encode(opaque_png()).decode("ascii")
            guest(ui, fixture_script + f'printf %s {payload} | base64 -D > "$source"\n',
                  "Could not prepare the synthetic image.")
            guest(ui, fixture_script + f"cat > \"$guard/pixels.js\" <<'JXA'\n{PIXELS}\nJXA\n",
                  "Could not prepare the guest pixel comparison.")
            model = prepare_appearance(ui, base + r'''
                owned_backup
                for attempt in {1..5}; do
                    if test "$account" -nt "$guard/fresh"; then break; fi
                    sleep 1
                done
                test "$account" -nt "$guard/fresh" || exit 71
                identity > "$backup/identity" || exit 72
                remote=$(public_skin) || exit 73
                model=default
                model_path="$backup/model"
                if [[ -z "$remote" ]]; then
                    if ! is_default; then
                        variant=$(field skin.variant)
                        [[ "$variant" == CLASSIC || "$variant" == SLIM ]] || exit 75
                        current_pixels > "$backup/default-pixels" || exit 77
                        printf '%s\n' "$variant" > "$backup/default-model"
                    fi
                else
                    test "$(field skin.variant) $(field skin.url)" = "$remote" || exit 74
                    model=$(field skin.variant)
                    [[ "$model" == CLASSIC || "$model" == SLIM ]] || exit 75
                    if bundled_default; then exit 80; fi
                    field skin.data | base64 -D > "$backup/skin.png" || exit 76
                    pixels "$backup/skin.png" > "$backup/pixels" || exit 77
                    if [[ "$model" == CLASSIC ]]; then restore="$skins/$restore_name-classic.png"; fi
                    if [[ "$model" == SLIM ]]; then restore="$skins/$restore_name-slim.png"; fi
                fi
                printf '%s\n' "$model" > "$model_path" || exit 78
                if [[ "$model" != default ]]; then (set -C; cat "$backup/skin.png" > "$restore"); fi
                pixels "$source" > "$guard/test-pixels" || exit 79
                if [[ "$model" == SLIM ]] && cmp -s "$guard/test-pixels" "$backup/pixels"; then exit 67; fi
                (set -C; cat "$source" > "$old")
                sync
                printf '%s\n' "$model"
            ''')
            stop(ui)
            ax = open_skins(ui)
            restore_name = synthetic.removesuffix("-slim") + "-original-" + model.lower()
            if model not in {"default", "CLASSIC", "SLIM"}:
                raise RuntimeError("Unexpected saved appearance classification.")
            if model != "default":
                pick(ax, restore_name, model)
            for reset in (True, False):
                cancel, _ = confirmation(ax, reset)
                cancel.click()
                ax.get_by_id("skin-prompt").expect_absent()
            pick(ax, synthetic, "SLIM")
            watch_state(ui, base, "restored")
            _, confirm = confirmation(ax, False)
            may_have_changed = True
            confirm.click()
            completed(ax, False)
            watch_state(ui, base, "applied")
            print("Live upload persisted the synthetic Slim skin and preserved the selected profile and cape.", flush=True)

            try:
                _, confirm = confirmation(ax, True)
                reset_at = int(time.time() - 2) * 1000
                confirm.click()
                completed(ax, True)
                watch_state(ui, base, "reset")
                verify_remote_appearance(ui, base, default=True, changed_at=reset_at, phase="reset")
                if model == "default":
                    watch_state(ui, base, "restored")
                    restored = True
                print("Live reset persisted the default skin and preserved the selected profile and cape.", flush=True)
            except (AssertionError, RuntimeError, TimeoutError) as error:
                # Report this against reset only after recovery succeeds.
                reset_failure = error
        finally:
            try:
                if may_have_changed and not restored:
                    verify_profiles(ui)
                    guest(ui, base + 'owned_backup\nidentity | cmp -s - "$backup/identity"',
                          "The original profile, order, or cape changed. Recovery requires review.")
                    if ui.process is None or ui.process.poll() is not None:
                        ax = open_skins(ui)
                    ax.get_by_id("refresh-account", name="Refresh Account").wait_until_actionable(120)
                    dismiss_pending_prompt(ax)
                    if model != "default":
                        pick(ax, restore_name, model)
                    _, confirm = confirmation(ax, model == "default")
                    restore_at = int(time.time() - 2) * 1000
                    confirm.click()
                    completed(ax, model == "default")
                    watch_state(ui, base, "restored")
                    verify_remote_appearance(ui, base, default=model == "default",
                                             changed_at=restore_at, phase="restore")
                    restored = True
            finally:
                stop(ui)
                guest(ui, base + r'''
                    owned_backup
                    if [[ -f "$backup/model" ]]; then
                        test ! -L "$backup/model"
                        model=$(cat "$backup/model")
                        if [[ "$model" != default ]]; then
                            [[ "$model" == CLASSIC || "$model" == SLIM ]]
                            restore="$skins/$restore_name-$(printf '%s' "$model" | tr A-Z a-z).png"
                        fi
                    fi
                ''' + CLEAN + (r'''
                    rm -f -- "$backup/skin.png" "$backup/model" "$backup/pixels" "$backup/identity" \
                        "$backup/default-pixels" "$backup/default-model" "$backup/owner"
                    rmdir "$backup"
                    sync
                ''' if not may_have_changed or restored else ''),
                      "Could not safely clean up the live skin fixture.")
                if may_have_changed and not restored:
                    raise RuntimeError("Original appearance restoration is unverified. "
                                       "The protected guest recovery copy was retained.")
    verify_profiles(ui)
    print("The original profile appearance was restored and verified.", flush=True)
    return reset_failure
