# Launcher Settings notifications

Launcher Settings displays these messages in the notification popup. The **Notifications** page controls its position within the window. The default is **Bottom right**. Status updates use a polite accessibility announcement. Errors use an assertive announcement.

| Area | Popup messages |
| --- | --- |
| Environment variables | “Saving environment variables…” while changes are being saved. Validation messages cover invalid names or values, duplicate names, the limit of 256 variables or 64 KiB of text, and malformed data such as “Expected an object with text values.” |
| Folders | Missing or invalid folder paths, folder names that cannot be represented in UTF‑8, “This instance folder is already in the list,” and “Close the instance editor before switching instance folders.” Finder and folder-picker failures can include system error details. |
| Network and Console | Out-of-range concurrent task and download limits, network retry limit, HTTP timeout, console line limit, or console font size. An unavailable console font can show “Enter the name of a font installed on this Mac.” |
| Minecraft and Java | Invalid game window dimensions, invalid memory limits, maximum memory below minimum memory, a missing or non-executable Java selection, invalid Java paths, and failures from Java detection, testing, installation, removal, or download cancellation. A successful test displays “Java test passed!” while the tested settings still match. |
| Java pins | “Could not confirm the Java {version} pin was saved. Retry saving.” or “Java {version} could not be found at {path}. The pin was saved. Instances can use automatic detection.” These pin-specific messages appear on the Java page. |
| Services, Proxy, and Tools | Invalid service or paste URLs, an invalid Microsoft client ID, a missing proxy address, an invalid proxy or JProfiler port, a non-executable tool, and missing or duplicate world-tool names. |
| Appearance and themes | An invalid custom accent color, “Drop one theme ZIP at a time,” and errors opening, importing, exporting, duplicating, or removing themes. Archive errors include missing or wrong definitions, unsupported pack formats, unsafe paths, invalid parent themes, and size or entry limits. |
| Loading and saving | “Invalid launcher settings reply,” “Connect to the Sheep backend to save these settings,” “Disconnected while saving settings,” “The backend changed. Retry saving the settings,” and other backend or filesystem errors. |

A save error takes precedence over other general operation errors. Java pin warnings, environment save progress, and successful Java test results can share the same popup with a general error. The environment save message clears when saving finishes. Dismissing a result hides the current message, and a new test or environment edit can show it again.

The native “Some settings couldn’t be saved” confirmation on window close and control-specific messages such as the **Clear All** confirmation are separate from this popup.
