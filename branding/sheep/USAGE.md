# Sheep Launcher icons

**Marshmallow** is the default white sheep on black. **Noir** is the black sheep on white. Both use the same rounded silhouette and have matching desktop and web exports.

![Marshmallow and Noir in the four macOS appearances](Marshmallow-and-Noir.png)

Each color includes an editable SVG and a 1024 × 1024 PNG with transparent corners.

| Marshmallow | Gold | Green | Blue | Coral | Noir |
| --- | --- | --- | --- | --- | --- |
| ![Marshmallow](artwork/marshmallow.png) | ![Gold](artwork/gold.png) | ![Green](artwork/green.png) | ![Blue](artwork/blue.png) | ![Coral](artwork/coral.png) | ![Noir](artwork/noir.png) |
| [SVG](artwork/marshmallow.svg) | [SVG](artwork/gold.svg) | [SVG](artwork/green.svg) | [SVG](artwork/blue.svg) | [SVG](artwork/coral.svg) | [SVG](artwork/noir.svg) |

## Platform files

| Platform | Marshmallow | Noir |
| --- | --- | --- |
| macOS | [Icon Composer](macos/SheepLauncher.icon) · [ICNS](macos/SheepLauncher.icns) · [Previews](macos/previews) | [Icon Composer](noir/macos/SheepLauncher.icon) · [ICNS](noir/macos/SheepLauncher.icns) · [Previews](noir/macos/previews) |
| Windows | [ICO](windows/SheepLauncher.ico) | [ICO](noir/windows/SheepLauncher.ico) |
| Linux | [hicolor](linux/hicolor) | [hicolor](noir/linux/hicolor) |
| Web | [Favicons and manifest](web) | [Favicons and manifest](noir/web) |

## macOS

After building the launcher and backend, run these commands from the repository root with Xcode 26 or later.

```sh
make -C branding/sheep/macos
open build/sheep/SheepLauncher.app
```

To use Noir, build with `make -C branding/sheep/macos ICON=Noir`. Run the default command again to restore Marshmallow. Quit and reopen the app after switching. The local app uses the development machine’s installed libraries. Rebuild it after changing either executable. The standalone executable always uses the Marshmallow ICNS.

In Icon Composer, keep the head and wool in one silhouette so the glass finish follows the outer edge. Clear appearances adapt to the desktop. Noir uses a lighter glass tint to keep its shape visible at Dock size.

## Windows and Linux

Each Windows ICO contains ten sizes from 16 to 256 px. For Linux, install the selected hicolor directory under the system or user icon directory and set `Icon=sheep-launcher` in the desktop entry. Each set includes a scalable SVG and PNGs from 16 to 1024 px.

## Web

Copy the selected web assets to the site root and insert the contents of that folder’s `head.html` into the page’s `<head>`. Adjust the paths and manifest start URL for a site hosted under a subdirectory. The Apple touch icon and maskable PNG extend to all four edges so the device can apply its own shape.
