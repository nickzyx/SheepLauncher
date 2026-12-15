// SPDX-License-Identifier: GPL-3.0-only
// Guest-only client. Never serialize AX text, identifiers, paths or values.
import AppKit
import ApplicationServices

struct Query: Decodable {
    let app: String
    let operation: String
    let id, role, name, scope, value: String?
    let timeout: Double
}

func finish(_ status: String) -> Never {
    print(status)
    exit(0)
}

let home = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("SheepQA")
guard FileManager.default.fileExists(atPath: home.appendingPathComponent(".guest-only").path),
      let arg = CommandLine.arguments.last else { finish("invalid") }
if arg == "authorize" {
    let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
    finish(AXIsProcessTrustedWithOptions([key: true] as CFDictionary) ? "trusted" : "denied")
}
guard AXIsProcessTrusted() else { finish("denied") }
if arg == "trust" { finish("trusted") }
guard let q = try? JSONDecoder().decode(Query.self, from: Data(arg.utf8)),
      q.app == "sheep" else { finish("invalid") }
let executable = home.appendingPathComponent("runtime/SheepLauncher.app/Contents/MacOS/SheepLauncher").path

func attr(_ node: AXUIElement, _ key: String) -> CFTypeRef? {
    var result: CFTypeRef?
    guard AXUIElementCopyAttributeValue(node, key as CFString, &result) == .success else { return nil }
    return result
}
func text(_ node: AXUIElement, _ key: String) -> String {
    attr(node, key) as? String ?? ""
}
func actions(_ node: AXUIElement) -> [String] {
    var result: CFArray?
    AXUIElementCopyActionNames(node, &result)
    return result as? [String] ?? []
}
func matches(_ node: AXUIElement) -> Bool {
    if let id = q.id, text(node, "AXIdentifier") != id { return false }
    if let role = q.role, text(node, "AXRole") != role { return false }
    if let name = q.name {
        return ["AXTitle","AXDescription","AXValue","AXHelp"].contains {
            text(node, $0).replacingOccurrences(of: "&", with: "").trimmingCharacters(in: .whitespacesAndNewlines) == name
        }
    }
    return true
}
let roles = ["AXWindow","AXSheet","AXGroup","AXButton","AXRadioButton","AXCheckBox","AXComboBox",
             "AXPopUpButton","AXTextField","AXTextArea","AXStaticText","AXRow","AXList","AXTable",
             "AXMenuItem","AXOutline","AXTabGroup","AXRadioGroup","AXCell","AXScrollArea"]
let allowed = ["AXPress","AXShowMenu","AXConfirm","AXCancel","AXPick","AXRaise"]
func summary(_ node: AXUIElement) -> String {
    let role = text(node,"AXRole")
    let ops = actions(node).filter { allowed.contains($0) }
    return ([roles.contains(role) ? role : "other", text(node,"AXIdentifier").isEmpty ? "-" : "id"] + ops).joined(separator: ",")
}
func probe() -> String {
    let apps = NSWorkspace.shared.runningApplications.filter { $0.executableURL?.path == executable }
    guard apps.count == 1, let app = apps.first else { return apps.isEmpty ? "starting" : "ambiguous" }
    let root = AXUIElementCreateApplication(app.processIdentifier)
    AXUIElementSetMessagingTimeout(root, 1)
    guard let window = attr(root,"AXFocusedWindow"), CFGetTypeID(window) == AXUIElementGetTypeID() else { return "window" }
    var stack: [(AXUIElement, Bool, Int)] = [(window as! AXUIElement, q.scope == nil, 0)]
    var found = [AXUIElement](), outline = [String]()
    var count = 0, scopes = 0
    while let (node, parent, depth) = stack.popLast() {
        count += 1
        if count > 2500 || depth > 64 { return "limit" }
        var pid: pid_t = 0
        guard AXUIElementGetPid(node, &pid) == .success, pid == app.processIdentifier else { continue }
        if attr(node, "AXHidden") as? Bool == true { continue }
        let isScope = q.scope.map { text(node, "AXIdentifier") == $0 } ?? false
        if isScope { scopes += 1 }
        let inside = parent || isScope
        if inside {
            if q.operation == "tree" { outline.append(String(depth) + "," + summary(node)) }
            else if matches(node) { found.append(node) }
        }
        for child in (attr(node, "AXChildren") as? [AXUIElement] ?? []).reversed() {
            stack.append((child,inside,depth+1))
        }
    }
    if scopes > 1 || found.count > 1 { return "ambiguous" }
    if q.operation == "tree" { return "tree:" + outline.joined(separator: ";") }
    guard let node = found.first else { return "missing" }
    if q.operation == "inspect" { return "info:" + summary(node) }
    if q.operation == "visible" { return "ok" }
    if q.operation == "checked" {
        return (attr(node,"AXValue") as? NSNumber)?.boolValue == true ? "ok" : "unchecked"
    }
    if q.operation == "selected" { return attr(node,"AXSelected") as? Bool == true ? "ok" : "unselected" }
    if q.operation == "value" { return text(node,"AXValue") == q.value ? "ok" : "different" }
    if attr(node,"AXEnabled") as? Bool == false { return "disabled" }
    if q.operation == "press" || q.operation == "actionable" {
        guard actions(node).contains("AXPress") else { return "unsupported" }
        if q.operation == "actionable" { return "ok" }
        return AXUIElementPerformAction(node,"AXPress" as CFString) == .success ? "ok" : "action-failed"
    }
    if q.operation == "fill" || q.operation == "focus" {
        let key = (q.operation == "fill" ? "AXValue" : "AXFocused") as CFString
        var writable = DarwinBoolean(false)
        guard AXUIElementIsAttributeSettable(node,key,&writable) == .success && writable.boolValue else { return "unsupported" }
        let value: CFTypeRef = q.operation == "fill" ? (q.value ?? "") as CFString : kCFBooleanTrue
        return AXUIElementSetAttributeValue(node,key,value) == .success ? "ok" : "action-failed"
    }
    return "invalid"
}

let deadline = ProcessInfo.processInfo.systemUptime + min(90, max(0,q.timeout))
while true {
    let result = autoreleasepool { probe() }
    if !["starting","window","missing","disabled","unsupported","unchecked","unselected","different"].contains(result)
        || ProcessInfo.processInfo.systemUptime >= deadline { finish(result) }
    RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.15))
}
