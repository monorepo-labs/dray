import SwiftUI

/// A base's setup, the desktop's BasePage and Android's SandboxBase.kt: its env, the runtime and
/// install it starts from, and the apps it builds. Save keeps it; Build base saves then builds, and
/// hands back to the provider's page, which shows the build.
struct SandboxBasePage: View {
    let at: KeyAt
    let repo: String
    @Environment(Sandboxes.self) private var sandboxes
    @Environment(NewTask.self) private var task
    @Environment(\.dismiss) private var dismiss
    /// Nil until read: nothing can be saved over a setup not seen yet.
    @State private var base: BoatBase?
    @State private var read = false
    @State private var setup = SetupEdit()
    @State private var detected: Set<String> = []
    /// Edited by the reader: a late detection no longer lands over it.
    @State private var touched = false
    @State private var revealed: [String: String]?
    @State private var shown: Set<String> = []
    @State private var openApps: Set<String> = []
    @State private var current = false
    @State private var pasting = false
    @State private var busy = false
    @State private var fixing: String?
    @State private var error: String?

    private var name: String { sandboxes.checkout(of: repo, on: at.server)?.name ?? Sandbox.repoName(repo) }
    private var hasBase: Bool { base?.ready == true }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: Theme.Space.m) {
                    Text([repo, setup.branch.trimmingCharacters(in: .whitespaces), sandboxes.label(at.account)].filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(Theme.Font.subhead).foregroundStyle(Theme.secondary).lineLimit(2)
                        .padding(.horizontal, Theme.Space.xs)
                    HStack(spacing: Theme.Space.s) {
                        Button { run({ try await sandboxes.saveSetup(at, repo, setup) }) { dismiss() } } label: {
                            Text("Save").frame(maxWidth: .infinity)
                        }
                        .buttonStyle(SecondaryButtonStyle(capsule: true))
                        Button {
                            run({
                                try await sandboxes.saveSetup(at, repo, setup)
                                try await sandboxes.build(at, repo, current: current)
                            }) {
                                sandboxes.watching = .init(at: at, repo: repo)
                                dismiss()
                            }
                        } label: {
                            Text(busy ? "Saving…" : "Build base").frame(maxWidth: .infinity)
                        }
                        .buttonStyle(CapsuleButtonStyle())
                    }
                    .disabled(busy || !read)
                    if let error { ErrorLine(error) }
                }
                environment
                setupGroup
                apps
            }
            .padding(.horizontal, Theme.Space.l)
            .padding(.top, Theme.Space.m)
            .padding(.bottom, Theme.Space.xl)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Theme.card.ignoresSafeArea())
        .foregroundStyle(Theme.text)
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        .task(id: repo) { await load() }
        .sheet(isPresented: $pasting) { PasteEnvSheet { addEnv($0) } }
    }

    // MARK: Sections

    private var environment: some View {
        section("Environment") {
            HeaderButton(icon: "doc.on.clipboard", label: "Paste .env") { pasting = true }
            HeaderButton(icon: "plus", label: "Add") { addEnv([EnvEdit(name: "", value: "")]) }
        } content: {
            RowGroup {
                if setup.env.isEmpty { none }
                ForEach(Array(setup.env.enumerated()), id: \.offset) { i, v in
                    if i > 0 { RowDivider() }
                    envRow(i, v)
                }
            }
        }
    }

    private var setupGroup: some View {
        section("Setup") {
            RowGroup {
                if hasBase {
                    Menu {
                        Picker("Base", selection: $current) {
                            Text("New").tag(false)
                            Text("Current").tag(true)
                        }
                    } label: {
                        SettingsRow("Base", value: current ? "Current" : "New", trailing: "chevron.up.chevron.down")
                    }
                } else {
                    SettingsRow("Base", value: "New", trailing: nil)
                }
                RowDivider()
                SetupField(label: "Runtime", text: field(\.runtime, "runtime"), detected: detected.contains("runtime"))
                RowDivider()
                SetupField(label: "Install", text: field(\.install, "install"), detected: detected.contains("install"))
            }
        }
    }

    private var apps: some View {
        section("Apps") {
            HeaderButton(icon: "plus", label: "Add") {
                let path = "app-\(setup.apps.count + 1)"
                edit { $0.apps.append(BaseApp(name: "", path: path, enabled: true, build: "", test: "")) }
                openApps.insert(path)
            }
        } content: {
            RowGroup {
                if setup.apps.isEmpty { none }
                ForEach(Array(setup.apps.enumerated()), id: \.element.path) { i, app in
                    if i > 0 { RowDivider() }
                    let failure = base?.failedApps?.first { $0.path == app.path }?.error
                    AppRow(app: app, open: openApps.contains(app.path), detected: detected, failure: failure,
                           fixing: fixing == app.path,
                           fix: failure.map { f in { fix(app, f) } },
                           toggle: { if openApps.contains(app.path) { openApps.remove(app.path) } else { openApps.insert(app.path) } },
                           change: { undetect, change in
                               edit(undetect) { s in
                                   if let j = s.apps.firstIndex(where: { $0.path == app.path }) { change(&s.apps[j]) }
                               }
                           })
                }
            }
        }
    }

    private var none: some View {
        Text("None").foregroundStyle(Theme.tertiary).font(Theme.Font.body)
            .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading).padding(.horizontal, Theme.Space.l)
    }

    private func section(_ label: String, @ViewBuilder actions: () -> some View = { EmptyView() },
                         @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            HStack {
                GroupLabel(label).padding(.horizontal, Theme.Space.m).frame(maxWidth: .infinity, alignment: .leading)
                actions()
            }
            content()
        }
    }

    /// One env var: a new one's name and value to type; a saved one's name, its value hidden until shown.
    private func envRow(_ i: Int, _ v: EnvEdit) -> some View {
        let saved = v.value == nil
        let visible = saved && shown.contains(v.name)
        return HStack(spacing: Theme.Space.m) {
            if saved {
                Text(v.name).monospaced().lineLimit(1).truncationMode(.middle).frame(maxWidth: .infinity, alignment: .leading)
            } else {
                TextField("Name", text: Binding(get: { setup.env.indices.contains(i) ? setup.env[i].name : "" }, set: { n in
                    edit { if $0.env.indices.contains(i) { $0.env[i].name = n.filter { $0.isLetter || $0.isNumber || $0 == "_" } } }
                }), prompt: Text("Name").foregroundStyle(Theme.tertiary))
                .monospaced()
                .textInputAutocapitalization(.characters)
                .autocorrectionDisabled()
            }
            // The same place either way, so a revealed value taking an edit keeps its focus.
            if saved && !visible {
                Text("••••••••").foregroundStyle(Theme.tertiary).frame(maxWidth: .infinity, alignment: .leading)
            } else {
                TextField("Value", text: Binding(get: {
                    guard setup.env.indices.contains(i) else { return "" }
                    return setup.env[i].value ?? revealed?[setup.env[i].name] ?? ""
                }, set: { value in edit { if $0.env.indices.contains(i) { $0.env[i].value = value } } }),
                          prompt: Text("Value").foregroundStyle(Theme.tertiary))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            }
            if saved {
                Button { reveal(v.name) } label: { Image(systemName: visible ? "eye.slash" : "eye") }
                    .buttonStyle(IconButtonStyle())
                    .accessibilityLabel(visible ? "Hide \(v.name)" : "Show \(v.name)")
            }
            Button { edit { if $0.env.indices.contains(i) { $0.env.remove(at: i) } } } label: { Image(systemName: "trash") }
                .buttonStyle(IconButtonStyle())
                .accessibilityLabel("Remove \(v.name)")
        }
        .font(Theme.Font.body)
        .padding(.leading, Theme.Space.l)
        .padding(.trailing, Theme.Space.xs)
        .frame(minHeight: 52)
    }

    // MARK: Work

    private func field(_ path: WritableKeyPath<SetupEdit, String>, _ key: String) -> Binding<String> {
        Binding(get: { setup[keyPath: path] }, set: { v in edit(key) { $0[keyPath: path] = v } })
    }

    private func edit(_ undetect: String? = nil, _ change: (inout SetupEdit) -> Void) {
        touched = true
        change(&setup)
        if let undetect { detected.remove(undetect) }
    }

    private func addEnv(_ vars: [EnvEdit]) {
        edit { s in
            for v in vars {
                if let i = s.env.firstIndex(where: { $0.name == v.name }) { s.env[i] = v } else { s.env.append(v) }
            }
        }
    }

    private func reveal(_ name: String) {
        Task {
            if revealed == nil { revealed = (try? await sandboxes.reveal(at, repo)) ?? [:] }
            if shown.contains(name) { shown.remove(name) } else { shown.insert(name) }
        }
    }

    private func load() async {
        await sandboxes.readBases(at)
        let found = sandboxes.bases[at]?.first { Sandbox.same($0.repo, repo) }
        base = found
        if found?.ready == true { current = true }
        apply(found, nil)
        read = true
        if let d = try? await sandboxes.detect(at, repo) { apply(found, d) }
    }

    private func apply(_ found: BoatBase?, _ detect: DetectedSetup?) {
        guard !touched else { return }
        let (next, marks) = Sandbox.withDetected(found?.setup, detect)
        setup = next
        detected = marks
        openApps = Set(next.apps.filter(\.enabled).prefix(1).map(\.path))
    }

    private func run(_ work: @escaping () async throws -> Void, after: @escaping () -> Void) {
        busy = true
        error = nil
        Task {
            do {
                try await work()
                after()
            } catch {
                self.error = error.localizedDescription
            }
            busy = false
        }
    }

    /// The task runs on the server holding the key, in its checkout of the repo, so its `dray sandbox` needs no machine named.
    private func fix(_ app: BaseApp, _ failure: String) {
        fixing = app.path
        error = nil
        Task {
            do {
                let cwd = try await sandboxes.checkout(at.server, repo)
                let key = try await task.start(on: at.server, cwd: cwd, prompt: Sandbox.fixPrompt(repo: repo, app: app, error: failure))
                // The root closes Settings and opens it.
                Push.shared.opening = key
            } catch {
                self.error = error.localizedDescription
            }
            fixing = nil
        }
    }
}

/// A grey header's small action: an icon and its label.
private struct HeaderButton: View {
    let icon: String
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: icon).font(.system(size: 12, weight: .semibold))
                Text(label).font(Theme.Font.footnoteStrong)
            }
            .foregroundStyle(Theme.secondary)
            .padding(.horizontal, Theme.Space.s)
            .frame(minHeight: 28)
            .contentShape(.rect)
        }
        .buttonStyle(RowButtonStyle())
    }
}

/// A labelled one-line field, marked where the checkout filled it.
private struct SetupField: View {
    let label: String
    @Binding var text: String
    let detected: Bool

    init(label: String, text: Binding<String>, detected: Bool) {
        self.label = label
        _text = text
        self.detected = detected
    }

    var body: some View {
        HStack(spacing: Theme.Space.m) {
            Text(label).foregroundStyle(Theme.secondary).frame(width: 64, alignment: .leading)
            TextField(label, text: $text, prompt: Text("None").foregroundStyle(Theme.tertiary))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            if detected {
                Image(systemName: "sparkles").font(.system(size: 13)).foregroundStyle(Theme.accent).accessibilityLabel("Detected")
            }
        }
        .font(Theme.Font.body)
        .padding(.horizontal, Theme.Space.l)
        .frame(minHeight: 52)
    }
}

/// An app the base builds: its switch and name, Failed with Fix where its build failed, and its commands when open.
private struct AppRow: View {
    let app: BaseApp
    let open: Bool
    let detected: Set<String>
    let failure: String?
    let fixing: Bool
    let fix: (() -> Void)?
    let toggle: () -> Void
    let change: (String?, (inout BaseApp) -> Void) -> Void
    /// Taken once: read off the live name, the first keystroke swapped the field for plain text.
    @State private var naming: Bool

    init(app: BaseApp, open: Bool, detected: Set<String>, failure: String?, fixing: Bool, fix: (() -> Void)?,
         toggle: @escaping () -> Void, change: @escaping (String?, (inout BaseApp) -> Void) -> Void) {
        self.app = app
        self.open = open
        self.detected = detected
        self.failure = failure
        self.fixing = fixing
        self.fix = fix
        self.toggle = toggle
        self.change = change
        _naming = State(initialValue: app.name.isEmpty)
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Theme.Space.m) {
                PickSwitch(label: app.name.isEmpty ? app.path : app.name,
                           isOn: Binding(get: { app.enabled }, set: { on in change(nil) { $0.enabled = on } }))
                if naming {
                    TextField("Name", text: Binding(get: { app.name }, set: { n in change(nil) { $0.name = n } }),
                              prompt: Text("Name").foregroundStyle(Theme.tertiary))
                        .autocorrectionDisabled()
                        .frame(maxWidth: .infinity)
                } else {
                    HStack(spacing: Theme.Space.s) {
                        Text(app.name).foregroundStyle(app.enabled ? Theme.text : Theme.tertiary).lineLimit(1)
                        if app.path != "." {
                            Text(app.path).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).lineLimit(1).truncationMode(.middle)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                if failure != nil {
                    Text("Failed").font(Theme.Font.subhead).foregroundStyle(Theme.destructive)
                    if fixing {
                        ProgressView().controlSize(.small)
                    } else if let fix {
                        Button(action: fix) { SmallPill("Fix") }.buttonStyle(RowButtonStyle())
                    }
                }
                Button(action: toggle) { Image(systemName: open ? "chevron.up" : "chevron.down") }
                    .buttonStyle(IconButtonStyle())
                    .accessibilityLabel(open ? "Collapse" : "Expand")
            }
            .font(Theme.Font.body)
            .padding(.leading, Theme.Space.l)
            .padding(.trailing, Theme.Space.xs)
            .frame(minHeight: 52)
            if open {
                RowDivider()
                SetupField(label: "Build", text: command(\.build, "build"), detected: detected.contains("\(app.path):build"))
                RowDivider()
                SetupField(label: "Test", text: command(\.test, "test"), detected: detected.contains("\(app.path):test"))
                if let failure {
                    Text(failure).font(Theme.Font.code).foregroundStyle(Theme.destructive)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, Theme.Space.l).padding(.bottom, Theme.Space.m)
                }
            }
        }
    }

    private func command(_ path: WritableKeyPath<BaseApp, String>, _ kind: String) -> Binding<String> {
        Binding(get: { app[keyPath: path] }, set: { v in change("\(app.path):\(kind)") { $0[keyPath: path] = v } })
    }
}

/// A pasted `.env`, read as it is typed: Add takes every variable it holds.
private struct PasteEnvSheet: View {
    let add: ([EnvEdit]) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        let vars = Sandbox.parseDotenv(text)
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.s) {
                    // Tall enough to tap into and to see a few lines at once.
                    TextEditor(text: $text)
                        .font(Theme.Font.code)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .scrollContentBackground(.hidden)
                        .focused($focused)
                        .frame(minHeight: 160)
                        .padding(Theme.Space.m)
                        .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
                    GroupLabel(vars.isEmpty ? "NAME=value, one a line." : vars.map(\.name).joined(separator: ", "))
                }
                .padding(.horizontal, 20)
                .padding(.top, 14)
            }
            .background(Theme.card.ignoresSafeArea())
            .navigationTitle("Paste .env")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(vars.isEmpty ? "Add" : "Add \(vars.count)") {
                        add(vars)
                        dismiss()
                    }
                    .fontWeight(.semibold)
                    .disabled(vars.isEmpty)
                }
            }
        }
        .presentationDetents([.medium, .large])
        // A sheet takes focus only once it has settled.
        .task {
            try? await Task.sleep(for: .milliseconds(400))
            focused = true
        }
    }
}
