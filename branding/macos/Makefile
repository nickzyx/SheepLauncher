# Assemble the local development app with the same backend and JARs as the CLI.
BUILD ?= $(CURDIR)/../../build/sheep
CONTENTS = $(BUILD)/SheepLauncher.app/Contents
PLIST = $(CONTENTS)/Info.plist
DOCK_PLUGIN = $(CONTENTS)/PlugIns/SheepDockTile.docktileplugin
NATIVE = ../../launcher/minecraft-workspace/src
VERSION := $(shell awk -F '"' '/^version = / {print $$2; exit}' ../../launcher/minecraft-workspace/Cargo.toml)

.PHONY: app
app: $(BUILD)/SheepLauncher $(BUILD)/sheep-backend dock-plugin
	mkdir -p "$(CONTENTS)/MacOS/jars" "$(CONTENTS)/Resources"
	install -m 755 "$(BUILD)/SheepLauncher" "$(BUILD)/sheep-backend" "$(CONTENTS)/MacOS/"
	install -m 644 "$(BUILD)"/jars/*.jar "$(CONTENTS)/MacOS/jars/"
	xcrun actool "$(CURDIR)/SheepLauncher.icon" --compile "$(CONTENTS)/Resources" \
		--output-partial-info-plist "$(PLIST)" --app-icon SheepLauncher \
		--enable-on-demand-resources NO --target-device mac \
		--minimum-deployment-target 13.0 --platform macosx
	install -m 644 "$(CURDIR)/SheepLauncher.icns" "$(CONTENTS)/Resources/"
	install -m 644 "$(CURDIR)/../../THIRD_PARTY_NOTICES.md" "$(CONTENTS)/Resources/"
	plutil -insert CFBundlePackageType -string APPL "$(PLIST)"
	plutil -insert CFBundleExecutable -string SheepLauncher "$(PLIST)"
	plutil -insert CFBundleIdentifier -string local.sheeplauncher.SheepLauncher "$(PLIST)"
	plutil -insert CFBundleName -string "Sheep Launcher" "$(PLIST)"
	plutil -insert CFBundleShortVersionString -string "$(VERSION)" "$(PLIST)"
	plutil -insert CFBundleVersion -string "$(VERSION)" "$(PLIST)"
	plutil -insert NSDockTilePlugIn -string SheepDockTile.docktileplugin "$(PLIST)"
	plutil -insert CFBundleURLTypes -json '[{"CFBundleURLName":"local.sheeplauncher.import","CFBundleURLSchemes":["sheeplauncher","modrinth"],"CFBundleTypeRole":"Viewer"}]' "$(PLIST)"
	plutil -insert CFBundleDocumentTypes -json '[{"CFBundleTypeName":"Minecraft Resource","CFBundleTypeExtensions":["jar","zip","mrpack","litemod"],"CFBundleTypeRole":"Viewer","LSHandlerRank":"Alternate"}]' "$(PLIST)"
	plutil -lint "$(PLIST)"
	touch "$(CONTENTS)/.."

.PHONY: dock-plugin
dock-plugin:
	mkdir -p "$(DOCK_PLUGIN)/Contents/MacOS" "$(DOCK_PLUGIN)/Contents/Resources"
	install -m 644 DockTile-Info.plist "$(DOCK_PLUGIN)/Contents/Info.plist"
	install -m 644 dock/[a-z]*.png "$(DOCK_PLUGIN)/Contents/Resources/"
	xcrun --sdk macosx clang -bundle -fobjc-arc -arch arm64 -arch x86_64 -mmacosx-version-min=12.3 \
		-framework AppKit "$(NATIVE)/dock_tile_plugin.m" -o "$(DOCK_PLUGIN)/Contents/MacOS/SheepDockTile"
	codesign --force --sign - "$(DOCK_PLUGIN)"
	codesign --verify --strict "$(DOCK_PLUGIN)"
