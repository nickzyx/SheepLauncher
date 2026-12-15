# SPDX-License-Identifier: GPL-3.0-only
"""AX controls shared by catalog installs and archive imports."""
from .archives import action, checked

MR_TITLE = "Select Optional Mods"
ATL_TITLE = "Select Mods To Install"
TRUST_TITLE = "Easy There!"
TRUST_LABEL = "I trust this modpack and wish to proceed regardless"


def prompt(ax, title, timeout=40, *, identifier="pack-prompt"):
    dialog = ax.get_by_id(identifier, name=title).wait_until_visible(timeout)
    role, identity, *_ = dialog.inspect()
    if role != "AXWindow" or identity != "id":
        raise AssertionError("Missing accessible pack dialog")
    return ax.within(identifier)


def row(dialog, index, name):
    return action(dialog, f"pack-prompt-item-{index}", name, "AXCheckBox")


def review_rows(dialog, *names):
    for name in names:
        item = dialog.get_by_role("AXStaticText", name=name).wait_until_visible()
        if "id" not in item.inspect():
            raise AssertionError("Missing stable ID for untrusted file")


def approve(dialog):
    accept = dialog.get_by_id("pack-prompt-accept", name="OK").wait_until_visible()
    accept.expect_disabled()
    dialog.get_by_id("pack-prompt-trust", name=TRUST_LABEL).wait_until_actionable(10)
    trust = action(dialog, "pack-prompt-trust", TRUST_LABEL, "AXCheckBox")
    checked(trust, False)
    trust.click()
    checked(trust, True)
    accept.wait_until_actionable()
    action(dialog, "pack-prompt-accept", "OK").click()


def default_optional(ax, provider):
    title, label = {
        "modrinth": (MR_TITLE, "OK"),
        "atlauncher": (ATL_TITLE, "Install"),
    }[provider]
    dialog = prompt(ax, title)
    action(dialog, "pack-prompt-accept", label).click()
