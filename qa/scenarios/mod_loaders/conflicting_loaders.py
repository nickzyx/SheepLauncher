# SPDX-License-Identifier: GPL-3.0-only
"""Review and apply stock loader conflicts on disposable profiles."""
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture


def conflicting_loaders(ui, app):
    for action in ("clean", "cancel", "changed", "invalid", "override", "custom", "keep", "disable", "uninstall"):
        print("Conflict exercise", action, flush=True)
        with fixture(ui, app, "conflicting-loaders", unique=True) as root:
            source = root + '''
                cd WoolSource
                test -f "$tag"
            '''
            ui.shell(source + r'''
                cat > mmc-pack.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"net.fabricmc.fabric-loader","version":"0.15.11","cachedName":"Fabric Loader"}]}
JSON
                cp mmc-pack.json original.json
            ''')
            if action == "clean":
                ui.shell(source + """printf '%s' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.1","important":true}]}' > mmc-pack.json""")
            ax = select_instance(ui, app)
            ax.get_by_id("sidebar-overview").click()
            ax.get_by_id("editor-nav-Version", name="Version").click()
            fabric = "instance-version-component/net.fabricmc.fabric-loader"
            forge = "instance-version-component/net.minecraftforge"
            ax.get_by_id("instance-version-component/net.minecraft").wait_until_visible(25)
            if action != "clean":
                ax.get_by_id(fabric).wait_until_visible(25)
            ax.get_by_id("install-component-loader").click()
            ax.get_by_id("instance-loader-choice/net.minecraftforge").click(45)
            ax.get_by_id("instance-version-catalog").wait_until_visible(15)
            install = ax.get_by_id("apply-component-version", name="Install")
            if action == "clean":
                install.wait_until_actionable(45)
                search = ax.get_by_id("instance-version-catalog-search", name="Search versions")
                search.fill("qa-no-such-loader-version")
                empty = ax.get_by_id("instance-version-catalog-status", name="No Results")
                empty.wait_until_visible()
                ax.get_by_id("history-back", name="Back").click()
                ax.get_by_id("instance-version-component/net.minecraft").wait_until_visible()
                ax.get_by_id("history-forward", name="Forward").click()
                search.run("value", value="qa-no-such-loader-version")
                empty.wait_until_visible()
                search.fill("")
                ax.get_by_id("refresh-component-catalog", name="Refresh").click()
            install.click(45)
            panel = "instance-loader-conflicts"
            if action != "clean":
                dialog = ax.get_by_id(panel, name="Resolve loader conflicts")
                dialog.wait_until_visible(30)
                if not {"AXWindow", "id"}.issubset(dialog.inspect()):
                    raise AssertionError("Loader conflicts must expose an accessible dialog.")
                prompt = ax.within(panel)
                prompt.get_by_id("instance-loader-conflict-submit").expect_absent()
                choice_action = "disable" if action in ("cancel", "changed", "invalid", "override", "custom") else action
                choice = prompt.get_by_id(f"instance-loader-conflict/net.fabricmc.fabric-loader/{choice_action}")
                if not {"AXButton", "AXPress"}.issubset(choice.inspect()):
                    raise AssertionError("The loader conflict action is inaccessible.")
                ui.shell(source + "cmp -s mmc-pack.json original.json")

                if action == "cancel":
                    ui.key("tab")
                    ui.key("esc")
                    ax.get_by_id(panel).expect_absent()
                    ax.get_by_id("instance-version-catalog").wait_until_visible()
                    install.click()
                    dialog.wait_until_visible(30)
                    prompt.get_by_id("instance-loader-conflict-cancel", name="Cancel").click()
                    ax.get_by_id(panel).expect_absent()
                    ax.get_by_id("history-back", name="Back").click()
                    ax.get_by_id(fabric).wait_until_visible()
                    ax.get_by_id(forge).expect_absent()
                    ui.stop(app, menu=False)
                    ui.shell(source + "cmp -s mmc-pack.json original.json")
                    continue

                if action in ("changed", "invalid", "override", "custom"):
                    problem = "The instance profile changed or could not be read. Review the installation again."
                    if action == "changed":
                        ui.shell(source + "sed -i '' 's/0.15.11/0.15.10/g' mmc-pack.json")
                    elif action == "invalid":
                        ui.shell(source + "printf '{' > mmc-pack.json")
                    else:
                        uid = "net.minecraftforge" if action == "override" else "net.fabricmc.fabric-loader"
                        ui.shell(source + f"""mkdir -p patches; printf '{{"uid":"{uid}","version":"0.15.11","name":"Synthetic"}}' > patches/{uid}.json; cp patches/{uid}.json override.json""")
                        problem = "The loader override path is unavailable or already in use."
                        if action == "custom":
                            problem = "The loader conflicts changed. Go back and review the installation again."
                    ui.shell(source + "cp mmc-pack.json external.json")
                    choice.click()
                    ax.get_by_id("instance-version-notice", name=problem).wait_until_visible(20)
                    prompt.get_by_id("instance-loader-conflict-cancel", name="Cancel").click()
                    ax.get_by_id("history-back", name="Back").click()
                    ui.stop(app, menu=False)
                    ui.shell(source + "cmp -s mmc-pack.json external.json")
                    if action in ("override", "custom"):
                        ui.shell(source + f"cmp -s patches/{uid}.json override.json")
                    continue

                choice.click()
            ax.get_by_id(forge).wait_until_visible(150)
            ax.get_by_id(panel).expect_absent()
            if action in ("clean", "uninstall"):
                ax.get_by_id(fabric).expect_absent()
            else:
                ax.get_by_id(fabric).wait_until_visible()
            ui.stop(app, menu=False)
            observation = ui.shell(source + f'''osascript -l JavaScript -e '
                ObjC.import("Foundation");
                const path = ObjC.unwrap($.NSFileManager.defaultManager.currentDirectoryPath) + "/mmc-pack.json";
                const text = ObjC.unwrap($.NSString.stringWithContentsOfFileEncodingError(
                    path, $.NSUTF8StringEncoding, null));
                const components = JSON.parse(text).components;
                const fabric = components.find(item => item.uid === "net.fabricmc.fabric-loader");
                const forge = components.find(item => item.uid === "net.minecraftforge");
                const action = "{action}";
                forge && !forge.disabled
                    && (action === "uninstall" || action === "clean" ? !fabric : fabric && Boolean(fabric.disabled) === (action === "disable"))
                    ? "verified" : "unexpected";
            ' ''')
            if observation != "verified":
                raise AssertionError("The installed loader or conflict action was not persisted.")
