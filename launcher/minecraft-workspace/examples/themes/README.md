# Writing Sheep color themes

Start with [Midnight](Midnight/theme.json). Give your folder a unique name, put `theme.json` inside it, then zip that folder. Import the ZIP in **Settings → Appearance**. The file uses sRGB colors in `#RGB` or `#RRGGBB` form. The three backdrop roles also accept `#RRGGBBAA`, with opacity last.

## Start from a preset

This example keeps Merino Dark's measured colors except for the hover fill and active tab. The selected tab has its own override. Removing that entry restores the preset color.

```json
{
  "format": "sheep-theme-v2",
  "name": "Blue hour",
  "mode": "dark",
  "extends": "dark",
  "semantic": {
    "background.hover": "#202A39"
  },
  "overrides": {
    "tabs.activeBackground": "#283D5A"
  }
}
```

Use a built-in ID for `extends`. Merino Dark is `dark`, Merino Light is `bright`, and the [catalog](../../src/workspace/preferences/schemes/presets.rs) lists the other IDs. Match the preset's light or dark mode. When you switch a preset copy to the other mode in the editor, Sheep uses that mode's Merino base and retains explicit edits.

## Pick a scope

| Section | What it changes |
| --- | --- |
| `palette` | A standalone theme requires `background`, `surface`, `text` and `accent`. Optional colors are `raised`, `border`, `sidebarBorder`, `secondary`, `onAccent`, `success`, `warning` and `danger`. |
| `semantic` | Sets a family such as `background.input`, `text.primary` or `border.panel`. A family can cover several areas. |
| `overrides` | Sets a specific role such as `settings.card`, `workspace.sidebarBorder` or `controls.primaryHover`. Use flat dotted keys. |
| `ansi` | Sets preview swatches by index from `"0"` through `"7"`. |
| `logColors` | Sets `Launcher`, `Message`, `Debug`, `Warning`, `Error`, `Fatal` or `FatalHighlight` for the console. |
| `metadata` | Optional extra information, such as author and license. |

A component override wins over a shared semantic color. Both take priority over palette defaults. Sheep fills unspecified colors from the selected base and derives matching colors for changed inputs. The launcher’s system or custom accent can replace default accents. Use a semantic or component override to pin a specific accent. The editor saves only the choices you made. Check the [family mappings](../../src/workspace/preferences/theme_v2.rs) and [component names](../../src/workspace/theme/registry.rs) for exact spelling. Sheep rejects unknown color keys so that typos do not silently change the appearance.

For older themes, see the [Cypress example](Cypress/theme.json). You can keep editing these in their original format.
