# Assemble the local development app with the same backend and JARs as the CLI.
BUILD ?= $(CURDIR)/../../../build/sheep
ICON ?= Marshmallow
ifeq ($(ICON),Noir)
ICON_DIR := $(CURDIR)/../noir/macos
else ifeq ($(ICON),Marshmallow)
ICON_DIR := $(CURDIR)
else
$(error ICON must be Marshmallow or Noir)
endif
CONTENTS = $(BUILD)/SheepLauncher.app/Contents
PLIST = $(CONTENTS)/Info.plist
VERSION := $(shell awk -F '"' '/^version = / {print $$2; exit}' ../../../launcher/minecraft-workspace/Cargo.toml)

.PHONY: app
app: $(BUILD)/SheepLauncher $(BUILD)/sheep-backend
	mkdir -p "$(CONTENTS)/MacOS/jars" "$(CONTENTS)/Resources"
	install -m 755 "$(BUILD)/SheepLauncher" "$(BUILD)/sheep-backend" "$(CONTENTS)/MacOS/"
	install -m 644 "$(BUILD)"/jars/*.jar "$(CONTENTS)/MacOS/jars/"
	xcrun actool "$(ICON_DIR)/SheepLauncher.icon" --compile "$(CONTENTS)/Resources" \
		--output-partial-info-plist "$(PLIST)" --app-icon SheepLauncher \
		--enable-on-demand-resources NO --target-device mac \
		--minimum-deployment-target 13.0 --platform macosx
	install -m 644 "$(ICON_DIR)/SheepLauncher.icns" "$(CONTENTS)/Resources/"
	plutil -insert CFBundlePackageType -string APPL "$(PLIST)"
	plutil -insert CFBundleExecutable -string SheepLauncher "$(PLIST)"
	plutil -insert CFBundleIdentifier -string local.sheeplauncher.SheepLauncher "$(PLIST)"
	plutil -insert CFBundleName -string "Sheep Launcher" "$(PLIST)"
	plutil -insert CFBundleShortVersionString -string "$(VERSION)" "$(PLIST)"
	plutil -insert CFBundleVersion -string "$(VERSION)" "$(PLIST)"
	plutil -lint "$(PLIST)"
	touch "$(CONTENTS)/.."
