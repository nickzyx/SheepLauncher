# SPDX-License-Identifier: GPL-3.0-only
"""Check native instance sorting against a disposable library."""
from contextlib import contextmanager
import time
from ax import AXError
from . import open_page
from .playtime import timed_instances, guest

MODES = {"Name": ("Name", (2, 0, 1)), "LastLaunch": ("Last launched", (1, 2, 0)), "Playtime": ("Playtime", (0, 1, 2))}
CARDS = (("WoolSource", "pack 2"), ("WoolHidden", "Pack 10"), ("WoolExcluded", "Éclair"))


@contextmanager
def preferences(ui, app, root):
    base = root + r"""
        prefs="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/library"
        localcfg="$prefs/launcher.cfg"
        test -d "$prefs" && test ! -L "$prefs" && test -f "$localcfg" && test ! -L "$localcfg"
        test -f "WoolSource/$tag"
        # Keep recovery data outside the disposable instance if shutdown fails.
        backup="$prefs/.qa-preferences-$tag"
    """
    guest(ui, base + r"""
        mkdir -m 700 "$backup"
        cp -p "$localcfg" "$backup/local-original"
        sed -En '/^InstSortMode=/p' ../sheeplauncher.cfg > "$backup/sort-original"
    """)
    try:
        yield base
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest(ui, base + r"""
            cp -p "$backup/local-original" "$localcfg"
            cmp -s "$backup/local-original" "$localcfg"
            sed -i '' '/^InstSortMode=/d' ../sheeplauncher.cfg
            sed -i '' "1r $backup/sort-original" ../sheeplauncher.cfg
            sed -En '/^InstSortMode=/p' ../sheeplauncher.cfg | cmp -s - "$backup/sort-original"
            rm -- "$backup/local-original" "$backup/sort-original"
            rmdir "$backup"
        """)


def order(ui, app, mode, indices=None):
    ax = ui.ax(app)
    for ident, label in CARDS:
        ax.get_by_id("instance/" + ident, name=label).wait_until_visible(45)
    indices = indices or MODES[mode][1]
    ident, label = CARDS[indices[0]]
    first = ax.get_by_id("instance/" + ident)
    first.click()
    try:
        first.focus(1)
    except AXError as error:
        if error.reason != "unsupported":
            raise
        print("AX focus unavailable, focusing the named synthetic tile visually", flush=True)
        ui.click(label, leftmost=True)
    for i, index in enumerate(indices):
        if i:
            ui.key("right")
        ax.get_by_id("instance-sidebar", name="Selected instance: " + CARDS[index][1]).wait_until_visible()
    print("Verified full card order for", mode, flush=True)


def exercise(ui, app, *, mode):
    initial = {"Name": "Playtime", "LastLaunch": "Name", "Playtime": "LastLaunch"}[mode]
    with timed_instances(ui, app) as root, preferences(ui, app, root) as base:
        guest(ui, base + f"initial={initial}\n" + r"""
            sed -i '' '/^InstSortMode=/d' "$cfg"
            sed -i '' "1a\\
InstSortMode=$initial
" "$cfg"
            sed -i '' '/^InstSortMode=/d' "$localcfg"
            cd WoolSource/views
            for x in WoolSource WoolHidden WoolExcluded; do
                case "$x" in
                    WoolSource) label="pack 2"; played=120; launched=1000 ;;
                    WoolHidden) label="Pack 10"; played=120; launched=3000 ;;
                    WoolExcluded) label=$(printf '\303\211clair'); played=10; launched=2000 ;;
                esac
                printf 'InstanceType=OneSix\nname=%s\niconKey=grass\ntotalTimePlayed=%s\nlastLaunchTime=%s\n' "$label" "$played" "$launched" > "$x/instance.cfg"
            done
        """)
        ui.launch(app)
        order(ui, app, initial)
        open_page(ui, app, "General")
        ax = ui.ax(app)
        def button(key):
            return ax.get_by_id("preferences-instance-sort", name="Sort instances by · " + MODES[key][0]).wait_until_actionable()
        control = button(initial)
        if not {"AXButton", "id", "AXPress"}.issubset(control.inspect()):
            raise AssertionError("Sort control missing action or role")
        control.click()
        ui.key("esc")
        button(initial).click()
        ui.key(mode[0].lower())
        ui.key("enter")
        button(mode)
        time.sleep(1)
        ui.stop(app, menu=False)
        guest(ui, base + f"mode={mode}\n" + r"""
            value=$(sed -n 's/^InstSortMode=//p' "$cfg")
            test "${value:-Name}" = "$mode" || exit 77
        """)
        ui.launch(app)
        order(ui, app, mode)
        ui.stop(app, menu=False)

        if mode == "LastLaunch":
            # QDirListing uses directory enumeration order for tied launch times.
            discovery = guest(ui, base + r"""
                cd WoolSource/views
                sed -i '' 's/^lastLaunchTime=.*/lastLaunchTime=3000/' WoolSource/instance.cfg
                /bin/ls -1f | grep -E '^Wool(Hidden|Source)$'
            """).splitlines()
            if sorted(discovery) != ["WoolHidden", "WoolSource"]:
                raise AssertionError("Could not establish synthetic source order")
            tied = tuple([x[0] for x in CARDS].index(name) for name in discovery)
            ui.launch(app)
            order(ui, app, mode, tied + (2,))
            ui.stop(app, menu=False)
            print("Equal launch timestamps retained source order", flush=True)
