# Sheep Launcher icons

Use **01 Charcoal** for the app and favicon. Each color has an editable SVG and a 1024 × 1024 PNG with transparent corners.

| 01 Charcoal | 02 Gold | 03 Green | 04 Blue | 05 Coral |
| --- | --- | --- | --- | --- |
| ![Charcoal](artwork/charcoal.png) | ![Gold](artwork/gold.png) | ![Green](artwork/green.png) | ![Blue](artwork/blue.png) | ![Coral](artwork/coral.png) |
| [SVG](artwork/charcoal.svg) | [SVG](artwork/gold.svg) | [SVG](artwork/green.svg) | [SVG](artwork/blue.svg) | [SVG](artwork/coral.svg) |

## macOS

| Light | Dark | Clear light | Clear dark |
| --- | --- | --- | --- |
| ![Light](macos/previews/Default.png) | ![Dark](macos/previews/Dark.png) | ![Clear light](macos/previews/ClearLight.png) | ![Clear dark](macos/previews/ClearDark.png) |

Open [SheepLauncher.icon](macos/SheepLauncher.icon) in Icon Composer to edit the background, wool and head layers. The system supplies the mask and glass finish. The clear previews show a sample appearance that changes with the desktop.

After building the launcher and backend, run these commands from the repository root with Xcode 26 or later.

```sh
make -C branding/sheep/macos
open build/sheep/SheepLauncher.app
```

Rebuild the local app after changing either executable. It uses the development machine’s installed libraries. The standalone executable uses [SheepLauncher.icns](macos/SheepLauncher.icns), which contains ten standard and Retina representations.

## Windows and Linux

Use [SheepLauncher.ico](windows/SheepLauncher.ico) for Windows application resources. It contains ten sizes from 16 to 256 px.

For Linux, install the contents of [hicolor](linux/hicolor) under the system or user hicolor icon directory and set `Icon=sheep-launcher` in the desktop entry. The set includes a scalable SVG and PNGs from 16 to 1024 px.

## Web

Copy the assets in [web](web) to the site root and insert the contents of [head.html](web/head.html) into the page’s `<head>`. Adjust the paths and manifest start URL for a site hosted under a subdirectory. The Apple touch icon and maskable PNG extend to all four edges so the device can apply its own shape.
