// activate <pid>: bring an app to the front without an Apple Event (osascript blocks while the app tracks a menu).
import AppKit
guard CommandLine.arguments.count == 2, let pid = Int32(CommandLine.arguments[1]),
      let app = NSRunningApplication(processIdentifier: pid) else { exit(2) }
app.activate(options: [])
