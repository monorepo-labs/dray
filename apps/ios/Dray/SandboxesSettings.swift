import SwiftUI
import UIKit

// SandboxesSettings.tsx, restated as Android's SandboxesSettings.kt (#2076, #2128):
// the accounts, each one's page (its key, size, sign-ins and bases), and a base's
// setup page (SandboxBase.swift). Same server calls, same order.

/// A string a sheet opens on.
private struct Opened: Identifiable {
    let id: String
}

/// Settings › Sandboxes: every connected account, each opening its page, with Add sandbox at the
/// title's right. Until one is connected, each provider's switch instead.
struct SandboxesSettings: View {
    @Environment(Store.self) private var store
    @Environment(Sandboxes.self) private var sandboxes
    @State private var connecting: Opened?
    @State private var adding: Opened?

    var body: some View {
        let servers = sandboxes.servers
        let connected = sandboxes.connected
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.Space.s) {
                if !connected.isEmpty {
                    let names = Sandbox.names(sandboxes.named)
                    RowGroup {
                        ForEach(Array(connected.enumerated()), id: \.element) { i, id in
                            if i > 0 { RowDivider(inset: 48) }
                            accountRow(id, names[id] ?? Sandbox.label(id), servers)
                        }
                    }
                } else if sandboxes.read {
                    RowGroup {
                        ForEach(Array(Sandbox.providers.enumerated()), id: \.element) { i, p in
                            if i > 0 { RowDivider(inset: 48) }
                            providerRow(p, servers)
                        }
                    }
                }
                GroupLabel(servers.isEmpty ? "Connect a server to keep a key on."
                           : "Each task gets a machine of its own, made by the server holding the key.")
                    .padding(.horizontal, Theme.Space.m)
            }
            .padding(.horizontal, Theme.Space.l)
            .padding(.top, Theme.Space.m)
        }
        .background(Theme.card.ignoresSafeArea())
        .foregroundStyle(Theme.text)
        .navigationTitle("Sandboxes")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    ForEach(Sandbox.providers, id: \.self) { p in Button(Sandbox.label(p), systemImage: "cloud") { adding = Opened(id: p) } }
                } label: {
                    // A label of its own: the bar draws a Label as its icon alone.
                    HStack(spacing: 4) {
                        Image(systemName: "plus")
                        Text("Add sandbox")
                    }
                    .font(Theme.Font.subhead)
                }
                .disabled(!servers.contains { !Sandbox.older(sandboxes.release($0), than: Sandbox.accountsSince) })
                .accessibilityIdentifier("add-sandbox")
            }
        }
        .task(id: servers) { await sandboxes.readAll() }
        .sheet(item: $connecting) { ConnectSheet(account: $0.id, fixed: nil) }
        .sheet(item: $adding) { ConnectSheet(account: $0.id, fixed: nil, add: true) }
    }

    /// A connected account: its name, red where the key stopped working, then its provider, login and server where they say more.
    private func accountRow(_ id: String, _ name: String, _ servers: [UUID]) -> some View {
        let key = sandboxes.keyServer(id)
        let account = key.flatMap { sandboxes.accounts[KeyAt(server: $0, account: id)] }
        let detail = [Sandbox.label(id), account?.login, servers.count > 1 ? key.map { store.name(of: $0) } : nil]
            .compactMap { $0 }.filter { $0 != name }
        return NavigationLink(value: SettingsPage.sandbox(id)) {
            ActionRow(label: name, detail: detail.isEmpty ? nil : detail.joined(separator: " · ")) {
                Image(systemName: "cloud.fill").foregroundStyle(account?.error != nil ? Theme.destructive : Theme.text)
            } trailing: {
                Image(systemName: "chevron.right").font(Theme.Font.footnoteStrong.font).foregroundStyle(Theme.tertiary)
            }
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityIdentifier("row.\(id)")
    }

    /// A provider before any account is connected: its mark and its switch, which opens Connect.
    private func providerRow(_ p: String, _ servers: [UUID]) -> some View {
        let old = !servers.isEmpty && servers.allSatisfy { sandboxes.tooOld.contains(KeyAt(server: $0, account: p)) }
        let enabled = !servers.isEmpty && !old
        return HStack(spacing: Theme.Space.m) {
            Image(systemName: "cloud").foregroundStyle(Theme.tertiary).frame(width: 20)
            Text(Sandbox.label(p)).frame(maxWidth: .infinity, alignment: .leading)
            PickSwitch(label: Sandbox.label(p), isOn: Binding(get: { false }, set: { if $0 { connecting = Opened(id: p) } }))
                .disabled(!enabled)
                .accessibilityIdentifier("switch.\(p)")
        }
        .font(Theme.Font.body)
        .frame(minHeight: 52)
        .padding(.leading, Theme.Space.l)
        .padding(.trailing, 14)
        .opacity(enabled ? 1 : 0.45)
    }
}

// MARK: A provider

/// One account's page, the desktop's Overview: the key and where it lives, the size new
/// tasks get, the sign-ins every base forks from, and a base per project.
struct SandboxAccountPage: View {
    let account: String
    @Environment(Store.self) private var store
    @Environment(Sandboxes.self) private var sandboxes
    @Environment(\.dismiss) private var dismiss
    @State private var error: String?
    @State private var replacing: Opened?
    @State private var removing = false
    @State private var signing: Opened?
    @State private var picking = false
    @State private var scheduling: Opened?
    @State private var editing: String?
    /// The watched build has been seen running, so its ending well lets go of it.
    @State private var seen = false

    private var label: String { Sandbox.label(account) }
    /// The account's own name: its org, else who the key is, numbered where two answer the same.
    private var title: String { Sandbox.names(sandboxes.named)[account] ?? label }

    var body: some View {
        Group {
            if let key = sandboxes.keyServer(account) {
                page(KeyAt(server: key, account: account))
            } else {
                Color.clear
            }
        }
        .background(Theme.card.ignoresSafeArea())
        .foregroundStyle(Theme.text)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        // Removed here or elsewhere: nothing left to show.
        .onChange(of: sandboxes.keyServer(account) == nil) { _, gone in if gone { dismiss() } }
    }

    private func page(_ at: KeyAt) -> some View {
        let bases = sandboxes.bases[at] ?? []
        let home = sandboxes.home[at]
        let building = bases.contains(where: \.building) || home?.updating == true
        let scheduled = bases.contains { $0.auto != nil }
        let watched = sandboxes.watching?.at == at ? sandboxes.watching.flatMap { w in bases.first { Sandbox.same($0.repo, w.repo) } } : nil
        return ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                account(at)
                signIns(at)
                basesGroup(at)
                if let error { ErrorLine(error) }
            }
            .padding(.horizontal, Theme.Space.l)
            .padding(.top, Theme.Space.m)
            .padding(.bottom, Theme.Space.xl)
        }
        .task(id: at) { await sandboxes.readPage(at) }
        // A build this page did not start (the CLI, an agent, an auto rebuild) is news from the server.
        .task(id: store.basesRevision[at.server]) { await sandboxes.readBases(at) }
        // A build moves on at the provider; an auto rebuild starts unasked, so a page with one set looks now and then.
        .task(id: "\(building)|\(scheduled)") {
            guard building || scheduled else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: building ? .seconds(2) : .seconds(30))
                guard !Task.isCancelled else { return }
                await sandboxes.readBases(at)
                if building { await sandboxes.readHome(at) }
            }
        }
        .onChange(of: sandboxes.watching) { seen = false }
        // A build that finished well lets go, so a later failure of the same base opens nothing unasked.
        .onChange(of: watched?.status, initial: true) { _, status in
            if status == "building" { seen = true } else if seen && status != "failed" { sandboxes.watching = nil }
        }
        .navigationDestination(item: $editing) { SandboxBasePage(at: at, repo: $0) }
        .sheet(item: $replacing, onDismiss: { Task { await sandboxes.readPage(at) } }) { _ in
            ConnectSheet(account: account, fixed: at.server)
        }
        .confirmationDialog("Disconnect \(title)?", isPresented: $removing, titleVisibility: .visible) {
            Button("Disconnect", role: .destructive) { act { try await sandboxes.disconnect(at) } }
        }
        .sheet(item: $signing, onDismiss: { Task { await sandboxes.readSignIns(at) } }) { SignInSheet(at: at, agent: $0.id) }
        .sheet(isPresented: $picking) {
            RepoSheet(at: at, bases: bases) { repo in
                picking = false
                editing = repo
            }
        }
        .sheet(item: $scheduling) { s in
            if let base = bases.first(where: { Sandbox.same($0.repo, s.id) }) {
                AutoSheet(base: base) { local in act { try await sandboxes.setAuto(at, s.id, local.map { Sandbox.toUtc($0) }) } }
            }
        }
        .sheet(isPresented: Binding(get: { watched.map { $0.building || $0.status == "failed" } ?? false },
                                    set: { if !$0 { sandboxes.watching = nil } })) {
            if let watched {
                BuildSheet(name: name(watched.repo), provider: sandboxes.label(account), base: watched) { act { try await sandboxes.cancel(at, watched.repo) } }
            }
        }
    }

    // MARK: Key and size

    /// The key row's line: the provider and login, where the title doesn't already say them.
    private func who(_ account: BoatAccount?) -> String {
        let line = [label, account?.login].compactMap { $0 }.filter { $0 != title }.joined(separator: " · ")
        return line.isEmpty ? label : line
    }

    @ViewBuilder private func account(_ at: KeyAt) -> some View {
        let account = sandboxes.accounts[at]
        let sizes = sandboxes.sizes[at]
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            RowGroup {
                HStack(spacing: Theme.Space.m) {
                    Image(systemName: "cloud.fill").foregroundStyle(account?.error != nil ? Theme.destructive : Theme.text).frame(width: 20)
                    Text(who(account)).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                    if sandboxes.servers.count > 1 { Text(store.name(of: at.server)).foregroundStyle(Theme.secondary).lineLimit(1) }
                    Menu {
                        Button("Replace key") { replacing = Opened(id: at.account) }
                        Button("Remove", role: .destructive) { removing = true }
                    } label: {
                        Image(systemName: "ellipsis").foregroundStyle(Theme.secondary).frame(width: 32, height: 44).contentShape(.rect)
                    }
                    .accessibilityLabel("\(title) options")
                }
                .font(Theme.Font.body)
                .padding(.leading, Theme.Space.l)
                .padding(.trailing, Theme.Space.s)
                .frame(minHeight: 52)
                if let sizes, !sizes.sizes.isEmpty {
                    RowDivider(inset: 48)
                    Menu {
                        Picker("Default size", selection: Binding(get: { sizes.picked }, set: { s in act { try await sandboxes.pickSize(at, s) } })) {
                            ForEach(sizes.sizes, id: \.id) { Text($0.label).tag($0.id) }
                        }
                    } label: {
                        SettingsRow("Default size", icon: "cpu", value: sizes.sizes.first { $0.id == sizes.picked }?.label ?? "",
                                    trailing: "chevron.up.chevron.down")
                    }
                    .accessibilityIdentifier("row.Default size")
                }
            }
            if let e = account?.error { ErrorLine(e) }
        }
    }

    // MARK: Sign-ins

    @ViewBuilder private func signIns(_ at: KeyAt) -> some View {
        let signIns = sandboxes.signIns[at]
        let home = sandboxes.home[at]
        let latest = Releases.shared.cli
        let added = (signIns?.added ?? []).filter { Sandbox.moreAgents.contains($0) }
        let addable = Sandbox.moreAgents.filter { !added.contains($0) }
        let homeBehind = home?.exists == true && home?.updating != true && Sandbox.behind(home?.dray, latest)
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            GroupLabel("Sign-ins").padding(.horizontal, Theme.Space.m)
            RowGroup {
                ForEach(Array((Sandbox.baseAgents + added).enumerated()), id: \.element) { i, agent in
                    if i > 0 { RowDivider(inset: 48) }
                    let signed = signIns?.of(agent)
                    Button { signing = Opened(id: agent) } label: {
                        ActionRow(label: Sandbox.agentLabel(agent), detail: Sandbox.signedInDetail(signed)) {
                            AgentIcon(agent: agent)
                        } trailing: {
                            if signed != nil {
                                Image(systemName: "checkmark").font(.system(size: 15, weight: .semibold)).foregroundStyle(Theme.add)
                                    .accessibilityLabel("Signed in")
                            } else {
                                SmallPill("Sign in")
                            }
                        }
                    }
                    .buttonStyle(RowButtonStyle())
                    .accessibilityIdentifier("signin.\(agent)")
                }
                if !addable.isEmpty {
                    RowDivider(inset: 48)
                    Menu {
                        ForEach(addable, id: \.self) { a in Button(Sandbox.agentLabel(a)) { signing = Opened(id: a) } }
                    } label: {
                        ActionRow(label: "Add agent") {
                            Image(systemName: "plus").foregroundStyle(Theme.secondary)
                        } trailing: { EmptyView() }
                    }
                }
                if home?.updating == true || homeBehind {
                    RowDivider(inset: 48)
                    Button {
                        if let latest { act { try await sandboxes.updateHomeDray(at, latest: latest) } }
                    } label: {
                        ActionRow(label: "Update Dray", detail: latest) {
                            Image(systemName: "arrow.up.circle").foregroundStyle(Theme.accent)
                        } trailing: {
                            if home?.updating == true { ProgressView().controlSize(.small) }
                        }
                    }
                    .buttonStyle(RowButtonStyle())
                    .disabled(home?.updating == true)
                }
            }
            if let e = home?.error { ErrorLine(e) }
        }
    }

    // MARK: Bases

    private func name(_ repo: String) -> String {
        store.projects.values.joined().first { Sandbox.slug($0.remote).map { Sandbox.same($0, repo) } == true }?.name ?? Sandbox.repoName(repo)
    }

    @ViewBuilder private func basesGroup(_ at: KeyAt) -> some View {
        let bases = sandboxes.bases[at] ?? []
        let repos = Sandbox.repos(store.projects.values.joined().map(\.remote), bases)
        let latest = Releases.shared.cli
        let upkeep = !Sandbox.older(sandboxes.release(at.server), than: Sandbox.upkeepSince)
        let locked = !Sandbox.basesReady(sandboxes.signIns[at])
        let offer = { (b: BoatBase?) in upkeep && b.map { $0.ready && !$0.building && Sandbox.behind($0.dray, latest) } == true }
        let behind = bases.filter(offer)
        let home = sandboxes.home[at]
        let homeBehind = home?.exists == true && home?.updating != true && Sandbox.behind(home?.dray, latest)
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            GroupLabel("Bases").padding(.horizontal, Theme.Space.m)
            RowGroup {
                ForEach(Array(repos.enumerated()), id: \.element) { i, repo in
                    if i > 0 { RowDivider(inset: 48) }
                    let base = bases.first { Sandbox.same($0.repo, repo) }
                    BaseRow(name: name(repo), base: base, locked: locked, latest: offer(base) ? latest : nil, upkeep: upkeep,
                            edit: { editing = repo },
                            watch: { sandboxes.watching = .init(at: at, repo: repo) },
                            rebuild: {
                                sandboxes.watching = .init(at: at, repo: repo)
                                act { try await sandboxes.build(at, repo, current: true) }
                            },
                            update: { if let latest { act { try await sandboxes.updateDray(at, repo, latest: latest) } } },
                            schedule: { scheduling = Opened(id: repo) })
                }
                if !repos.isEmpty { RowDivider(inset: 48) }
                Button { picking = true } label: {
                    ActionRow(label: "Add from GitHub", dim: locked) {
                        Image("mark-github").resizable().scaledToFit().frame(width: 18, height: 18)
                            .foregroundStyle(locked ? Theme.dim : Theme.text)
                    } trailing: {
                        if locked { Image(systemName: "lock.fill").font(.system(size: 13)).foregroundStyle(Theme.tertiary) }
                    }
                }
                .buttonStyle(RowButtonStyle())
                .disabled(locked)
                if behind.count >= 2 {
                    RowDivider(inset: 48)
                    Button {
                        guard let latest else { return }
                        for b in behind { act { try await sandboxes.updateDray(at, b.repo, latest: latest) } }
                        if homeBehind { act { try await sandboxes.updateHomeDray(at, latest: latest) } }
                    } label: {
                        ActionRow(label: "Update all", detail: latest) {
                            Image(systemName: "arrow.up.circle").foregroundStyle(Theme.accent)
                        } trailing: { EmptyView() }
                    }
                    .buttonStyle(RowButtonStyle())
                }
            }
            if locked { GroupLabel("Sign in to GitHub and an agent to set up a base.").padding(.horizontal, Theme.Space.m) }
        }
    }

    private func act(_ work: @escaping () async throws -> Void) {
        error = nil
        Task {
            do { try await work() } catch { self.error = error.localizedDescription }
        }
    }
}

/// A base: its state as an icon and a line, then what can be done with it — Set up before one is
/// built, Rebuild after, nothing while one runs — and ⋯ for Edit and Auto rebuild.
private struct BaseRow: View {
    let name: String
    let base: BoatBase?
    let locked: Bool
    /// The release to offer Update Dray to, where this base is behind it.
    let latest: String?
    let upkeep: Bool
    let edit: () -> Void
    let watch: () -> Void
    let rebuild: () -> Void
    let update: () -> Void
    let schedule: () -> Void

    var body: some View {
        let failedApps = base?.failedApps?.count ?? 0
        let failed = base?.status == "failed"
        let building = base?.building == true
        HStack(spacing: Theme.Space.m) {
            Group {
                if building {
                    ProgressView().controlSize(.small)
                } else if failed {
                    Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.destructive).accessibilityLabel("Failed")
                } else if base?.ready == true {
                    Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(failedApps == 0 ? Theme.add : Theme.urgent)
                        .accessibilityLabel("Ready")
                } else {
                    Image(systemName: "circle").foregroundStyle(Theme.tertiary).accessibilityLabel("Not built")
                }
            }
            .frame(width: 20)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).lineLimit(1)
                if let line = detail(failedApps) {
                    // One text that wraps, the schedule's icon inline, so a long state never pushes the schedule off the row.
                    line.font(Theme.Font.footnote).foregroundStyle(failed ? Theme.destructive : Theme.tertiary).lineLimit(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, Theme.Space.s)
            if !building {
                if base?.ready == true {
                    if let latest {
                        Button(action: update) { Image(systemName: "arrow.up.circle").foregroundStyle(Theme.accent) }
                            .buttonStyle(IconButtonStyle())
                            .accessibilityLabel("Update Dray to \(latest)")
                    }
                    Button(action: rebuild) { Image(systemName: "arrow.clockwise") }
                        .buttonStyle(IconButtonStyle())
                        .accessibilityLabel("Rebuild")
                } else {
                    Button(action: edit) { SmallPill("Set up", enabled: !locked) }
                        .buttonStyle(RowButtonStyle())
                        .disabled(locked)
                }
            }
            if base?.built == true {
                Menu {
                    Button("Edit", action: edit)
                    if upkeep {
                        Button(action: schedule) {
                            Text("Auto rebuild")
                            Text(base?.auto.map { $0.every == "daily" ? "Daily" : "Weekly" } ?? "Off")
                        }
                    }
                } label: {
                    Image(systemName: "ellipsis").foregroundStyle(Theme.secondary).frame(width: 32, height: 44).contentShape(.rect)
                }
                .accessibilityLabel("\(name) base")
            }
        }
        .font(Theme.Font.body)
        .padding(.leading, Theme.Space.l)
        .padding(.trailing, Theme.Space.s)
        .frame(minHeight: 60)
        .contentShape(.rect)
        .onTapGesture { if failed || building { watch() } }
    }

    private func detail(_ failedApps: Int) -> Text? {
        guard let base else { return nil }
        var line: String?
        if base.building {
            line = base.job == "updateDray" ? "Updating" : "Building"
        } else if base.status == "failed" {
            line = "Failed"
        } else if base.ready, let built = base.builtAt {
            line = "Ready · \(shortDate(built))"
            if failedApps > 0 { line! += failedApps == 1 ? " · 1 app failed" : " · \(failedApps) apps failed" }
        }
        let auto = base.auto.map { Sandbox.autoLabel(Sandbox.toLocal($0)) }
        switch (line, auto) {
        case let (l?, a?): return Text("\(l) · \(Image(systemName: "repeat")) \(a)")
        case let (l?, nil): return Text(l)
        case let (nil, a?): return Text("\(Image(systemName: "repeat")) \(a)")
        default: return nil
        }
    }

    private func shortDate(_ iso: String) -> String {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let date = f.date(from: iso) ?? ISO8601DateFormatter().date(from: iso)
        return date?.formatted(.dateTime.month(.abbreviated).day()) ?? ""
    }
}

// MARK: Sheets

/// An API key onto a paired server, the one picked or `fixed` for Replace key: as account `account`'s,
/// or with `add` as a new account on its provider, whose id the server picks. Cleared once sent.
private struct ConnectSheet: View {
    let account: String
    let fixed: UUID?
    var add = false
    @Environment(Store.self) private var store
    @Environment(Sandboxes.self) private var sandboxes
    @Environment(\.dismiss) private var dismiss
    @State private var picked: UUID?
    @State private var key = ""
    @State private var busy = false
    @State private var error: String?
    @FocusState private var focused: Bool

    private var provider: String { Sandbox.provider(of: account) }
    private var label: String { Sandbox.label(provider) }
    private var servers: [UUID] {
        sandboxes.servers.filter {
            add ? !Sandbox.older(sandboxes.release($0), than: Sandbox.accountsSince) : !sandboxes.tooOld.contains(KeyAt(server: $0, account: account))
        }
    }
    private var server: UUID? { fixed ?? picked.flatMap { servers.contains($0) ? $0 : nil } ?? servers.first }
    private var ready: Bool { server != nil && !key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !busy }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.xl) {
                    RowGroup(radius: Theme.Radius.group) {
                        if let url = Sandbox.keyPages[provider].flatMap(URL.init(string:)) {
                            Link(destination: url) { SettingsRow("Open \(label)", icon: "key", trailing: "arrow.up.right") }
                                .buttonStyle(RowButtonStyle())
                        }
                    }
                    VStack(alignment: .leading, spacing: Theme.Space.s) {
                        RowGroup(radius: Theme.Radius.group) {
                            if fixed == nil && servers.count > 1 {
                                Menu {
                                    Picker("Server", selection: Binding(get: { server }, set: { picked = $0 })) {
                                        ForEach(servers, id: \.self) { Text(store.name(of: $0)).tag(Optional($0)) }
                                    }
                                } label: {
                                    SettingsRow("Server", value: server.map { store.name(of: $0) } ?? "", trailing: "chevron.up.chevron.down")
                                }
                                RowDivider(inset: 0)
                            }
                            HStack(spacing: Theme.Space.m) {
                                Text("Key").foregroundStyle(Theme.secondary).frame(width: 72, alignment: .leading)
                                // Not a password's content type: no password manager offers to fill or save it.
                                SecureField("Key", text: $key, prompt: Text("API key").foregroundStyle(Theme.tertiary))
                                    .textContentType(.oneTimeCode)
                                    .textInputAutocapitalization(.never)
                                    .autocorrectionDisabled()
                                    .focused($focused)
                                    .submitLabel(.done)
                                    .onSubmit { Task { await submit() } }
                                    .disabled(busy)
                            }
                            .font(Theme.Font.body)
                            .padding(.horizontal, Theme.Space.l)
                            .frame(minHeight: 52)
                        }
                        Group {
                            if let error { Text(error).foregroundStyle(Theme.destructive) }
                            else if let server { Text("Kept on \(store.name(of: server)), never on this phone.").foregroundStyle(Theme.tertiary) }
                        }
                        .font(Theme.Font.footnote)
                        .padding(.horizontal, Theme.Space.xs)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 14)
            }
            .background(Theme.card.ignoresSafeArea())
            .navigationTitle(fixed == nil ? "Connect \(label)" : "Replace key")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? "Connecting…" : "Connect") { Task { await submit() } }.fontWeight(.semibold).disabled(!ready)
                }
            }
        }
        .interactiveDismissDisabled(busy)
        // A sheet takes focus only once it has settled.
        .task {
            try? await Task.sleep(for: .milliseconds(400))
            focused = true
        }
    }

    private func submit() async {
        guard ready, let server else { return }
        busy = true
        error = nil
        do {
            let sent = key.trimmingCharacters(in: .whitespacesAndNewlines)
            if add {
                try await sandboxes.add(server, provider: provider, key: sent)
            } else {
                try await sandboxes.connect(KeyAt(server: server, account: account), key: sent)
            }
            key = ""
            Haptic.success()
            dismiss()
        } catch {
            self.error = sentence(error.localizedDescription)
            busy = false
        }
    }
}

/// One agent's sign-in on the provider's sign-ins sandbox, the desktop's SignInDialog: each step
/// while the sandbox is made and the agent installed, then its page, its code, and for Claude the
/// code its page gives back.
private struct SignInSheet: View {
    let at: KeyAt
    let agent: String
    @Environment(Sandboxes.self) private var sandboxes
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var attempt = 0
    @State private var progress: SignInProgress?
    @State private var error: String?
    @State private var code = ""
    @State private var copied = false

    private var state: String? { progress?.state }
    /// A code on its way is never walked away from: the agent's answer to it is what the reader waits on.
    private var checking: Bool { state == "checking" }
    private var ended: Bool { error != nil || state == "done" || state == "failed" }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.l) { content }
                    .padding(.horizontal, 20)
                    .padding(.top, 14)
                    .padding(.bottom, Theme.Space.xl)
            }
            .background(Theme.card.ignoresSafeArea())
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    HStack(spacing: Theme.Space.s) {
                        AgentIcon(agent: agent)
                        Text("\(Sandbox.agentLabel(agent)) on \(sandboxes.label(at.account))").font(Theme.Font.headline)
                    }
                }
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() }.disabled(checking) }
            }
        }
        .interactiveDismissDisabled(checking)
        .presentationDetents([.medium, .large])
        .task(id: attempt) { await run() }
        .onDisappear { if !ended { Task { await sandboxes.signInCancel(at) } } }
    }

    @ViewBuilder private var content: some View {
        let p = progress
        if p == nil && error == nil { StepLine(state: "running", label: "Starting sign-in") }
        if let p, let url = p.url.flatMap(URL.init(string:)), state == "waiting" || checking {
            Button { openURL(url) } label: {
                HStack(spacing: Theme.Space.s) { Text("Open sign-in page"); Image(systemName: "arrow.up.right") }
            }
            .buttonStyle(CapsuleButtonStyle())
            .disabled(checking)
            if let shown = p.code {
                RowGroup(radius: Theme.Radius.group) {
                    HStack {
                        Text(shown).font(Theme.Font.headline).tracking(2).frame(maxWidth: .infinity)
                        Button {
                            UIPasteboard.general.string = shown
                            copied = true
                            Haptic.tap()
                        } label: { Image(systemName: copied ? "checkmark" : "doc.on.doc") }
                            .buttonStyle(IconButtonStyle())
                            .accessibilityLabel("Copy code")
                    }
                    .padding(.leading, Theme.Space.l)
                    .padding(.trailing, Theme.Space.s)
                    .frame(minHeight: 52)
                }
            }
            if p.paste == true {
                RowGroup(radius: Theme.Radius.group) {
                    HStack(spacing: Theme.Space.s) {
                        SecureField("Code", text: $code, prompt: Text("Paste the code").foregroundStyle(Theme.tertiary))
                            .textContentType(.oneTimeCode)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.done)
                            .onSubmit(sendCode)
                            .disabled(checking)
                        Button(action: sendCode) { SmallPill("Done", enabled: !checking && !code.trimmingCharacters(in: .whitespaces).isEmpty) }
                            .buttonStyle(RowButtonStyle())
                            .disabled(checking || code.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                    .font(Theme.Font.body)
                    .padding(.leading, Theme.Space.l)
                    .padding(.trailing, Theme.Space.s)
                    .frame(minHeight: 52)
                }
            }
        }
        if let p, state != "failed", !(state == "waiting" && p.paste == true) {
            StepLine(state: state == "done" ? "done" : "running", label: p.step, dim: state == "waiting" || checking)
        }
        if let p, state == "failed" {
            StepLine(state: "failed", label: p.step)
            if let e = p.error { ErrorLine(e) }
        }
        if let error { ErrorLine(error) }
        if state == "failed" || error != nil {
            Button("Try again") { attempt += 1 }.buttonStyle(CapsuleButtonStyle())
        }
    }

    /// Starts the sign-in, then asks after it on a timer until it ends. A loop, not an answer arming the
    /// next ask: an answer equal to the last changes nothing, and polling keyed on a change would stall.
    private func run() async {
        progress = nil
        error = nil
        code = ""
        do {
            progress = try await sandboxes.signInStart(at, agent)
        } catch {
            if !Task.isCancelled { self.error = sentence(error.localizedDescription) }
            return
        }
        while let p = progress, p.state != "done", p.state != "failed" {
            // The server asks the sandbox at most every 3s while the reader is at the page.
            try? await Task.sleep(for: p.state == "waiting" ? .milliseconds(1500) : .seconds(1))
            if Task.isCancelled { return }
            guard let next = try? await sandboxes.signInProgress(at) else { continue }
            guard next.agent == agent else { error = "The sign-in ended. Start it again."; return }
            progress = next
        }
        if progress?.state == "done" {
            Haptic.success()
            try? await Task.sleep(for: .milliseconds(600))
            if !Task.isCancelled { dismiss() }
        }
    }

    private func sendCode() {
        let sent = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard var p = progress, !sent.isEmpty, !checking else { return }
        p.state = "checking"
        p.step = "Checking code"
        p.error = nil
        progress = p
        Task { try? await sandboxes.signInCode(at, sent) }
    }
}

/// A repo the sign-ins sandbox's GitHub login reaches, to set a base up for: any repo, not only one Dray has a checkout of.
private struct RepoSheet: View {
    let at: KeyAt
    let bases: [BoatBase]
    let pick: (String) -> Void
    @Environment(Sandboxes.self) private var sandboxes
    @Environment(\.dismiss) private var dismiss
    @State private var repos: [GithubRepo]?
    @State private var error: String?
    @State private var query = ""

    var body: some View {
        let wanted = query.trimmingCharacters(in: .whitespaces).lowercased()
        let shown = (repos ?? []).filter { wanted.isEmpty || $0.slug.lowercased().contains(wanted) }
        NavigationStack {
            List {
                if let error {
                    Text(sentence(error)).foregroundStyle(Theme.destructive)
                } else if repos == nil {
                    StepLine(state: "running", label: "Reading GitHub repos", dim: true)
                } else if shown.isEmpty {
                    Text("No repos").foregroundStyle(Theme.secondary)
                } else {
                    ForEach(shown, id: \.slug) { r in
                        Button { pick(r.slug) } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(Sandbox.repoName(r.slug)).foregroundStyle(Theme.text).lineLimit(1)
                                    Text(r.slug.split(separator: "/").first.map(String.init) ?? "")
                                        .font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                                }
                                Spacer()
                                if bases.contains(where: { Sandbox.same($0.repo, r.slug) && $0.ready }) {
                                    Image(systemName: "checkmark").foregroundStyle(Theme.add).accessibilityLabel("Has a base")
                                }
                            }
                        }
                    }
                }
            }
            .themedList()
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search repos")
            .navigationTitle("Base from GitHub")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .task {
            do { repos = try await sandboxes.githubRepos(at) } catch { self.error = error.localizedDescription }
        }
    }
}

/// A base building, step by step, the desktop's BuildDialog: Cancel, or leave it running.
private struct BuildSheet: View {
    let name: String
    let provider: String
    let base: BoatBase
    let cancel: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let failed = base.status == "failed"
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.l) {
                    RowGroup(radius: Theme.Radius.group) {
                        ForEach(Array((base.steps ?? []).enumerated()), id: \.offset) { i, step in
                            if i > 0 { RowDivider(inset: 44) }
                            HStack(spacing: Theme.Space.m) {
                                StepMark(state: step.state)
                                Text(step.name).font(Theme.Font.subhead).foregroundStyle(step.state == "waiting" ? Theme.tertiary : Theme.text)
                                    .lineLimit(1)
                                Spacer(minLength: 0)
                                if let d = step.detail {
                                    Text(d).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).lineLimit(1).truncationMode(.middle)
                                }
                            }
                            .padding(.horizontal, Theme.Space.l)
                            .frame(minHeight: 44)
                        }
                    }
                    if failed, let e = base.error { ErrorLine(e) }
                    if failed {
                        Button("Close") { dismiss() }.buttonStyle(CapsuleButtonStyle())
                    } else {
                        HStack(spacing: Theme.Space.s) {
                            Button {
                                cancel()
                                dismiss()
                            } label: { Text("Cancel").frame(maxWidth: .infinity) }
                                .buttonStyle(SecondaryButtonStyle(capsule: true))
                            Button { dismiss() } label: { Text("Run in background").frame(maxWidth: .infinity) }
                                .buttonStyle(CapsuleButtonStyle())
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 14)
                .padding(.bottom, Theme.Space.xl)
            }
            .background(Theme.card.ignoresSafeArea())
            .navigationTitle("\(name) base")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Text(provider).font(Theme.Font.footnote).foregroundStyle(Theme.secondary) } }
        }
        .presentationDetents([.medium, .large])
    }
}

/// Auto rebuild, the desktop's submenu: Off, Daily or Weekly, then the day and the hour, in the reader's own zone.
private struct AutoSheet: View {
    let set: (AutoRebuild?) -> Void
    @State private var auto: AutoRebuild?

    init(base: BoatBase, set: @escaping (AutoRebuild?) -> Void) {
        self.set = set
        _auto = State(initialValue: base.auto.map { Sandbox.toLocal($0) })
    }

    var body: some View {
        PickSheet(title: "Auto rebuild") {
            PickSection(nil, footer: "In this phone's time zone.") {
                ChipRow {
                    ForEach(["", "daily", "weekly"], id: \.self) { every in
                        PickChip(label: ["daily": "Daily", "weekly": "Weekly"][every] ?? "Off", selected: (auto?.every ?? "") == every) {
                            change(every.isEmpty ? nil : { var a = auto ?? Sandbox.autoStart; a.every = every; return a }())
                        }
                    }
                }
            }
            if let a = auto {
                PickCard {
                    if a.every == "weekly" {
                        PickMenu("Day", value: Sandbox.weekdays[a.day]) {
                            Picker("Day", selection: Binding(get: { a.day }, set: { d in var n = a; n.day = d; change(n) })) {
                                ForEach(0..<7, id: \.self) { Text(Sandbox.weekdays[$0]).tag($0) }
                            }
                        }
                        PickDivider()
                    }
                    PickMenu("At", value: Sandbox.clock(a.minute)) {
                        Picker("At", selection: Binding(get: { a.minute }, set: { m in var n = a; n.minute = m; change(n) })) {
                            ForEach(0..<24, id: \.self) { Text(Sandbox.clock($0 * 60)).tag($0 * 60) }
                        }
                    }
                }
            }
        }
        .presentationDetents([.medium])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(38)
        .presentationBackground(Theme.card)
    }

    private func change(_ next: AutoRebuild?) {
        auto = next
        set(next)
    }
}

// MARK: Pieces shared with the base page

/// A 52pt row: an icon in a 20pt lane, its label and a grey detail, then what it holds.
struct ActionRow<Icon: View, Trailing: View>: View {
    let label: String
    var detail: String?
    var dim = false
    @ViewBuilder let icon: Icon
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(spacing: Theme.Space.m) {
            icon.frame(width: 20)
            VStack(alignment: .leading, spacing: 1) {
                Text(label).foregroundStyle(dim ? Theme.tertiary : Theme.text).lineLimit(1)
                if let detail { Text(detail).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).lineLimit(1) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            trailing
        }
        .font(Theme.Font.body)
        .padding(.leading, Theme.Space.l)
        .padding(.trailing, 14)
        .frame(minHeight: 52)
        .contentShape(.rect)
    }
}

/// A small filled capsule: a row's one action. Drawn only; the row or a button around it takes the tap.
struct SmallPill: View {
    let label: String
    var enabled = true

    init(_ label: String, enabled: Bool = true) {
        self.label = label
        self.enabled = enabled
    }

    var body: some View {
        Text(label)
            .font(Theme.Font.subhead)
            .foregroundStyle(Theme.onPrimary)
            .lineLimit(1)
            .padding(.horizontal, 12)
            .frame(height: 30)
            .background(Theme.primary, in: Capsule())
            .opacity(enabled ? 1 : 0.45)
    }
}

/// An agent's mark, or GitHub's.
struct AgentIcon: View {
    let agent: String

    var body: some View {
        Group {
            if let harness = Sandbox.agentHarness(agent) {
                AgentMark(harness: harness)
            } else {
                Image("mark-github").resizable().scaledToFit()
            }
        }
        .foregroundStyle(Theme.text)
        .frame(width: 18, height: 18)
    }
}

struct ErrorLine: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(sentence(text)).font(Theme.Font.subhead).foregroundStyle(Theme.destructive).padding(.horizontal, Theme.Space.xs)
    }
}

/// A step's state as its mark: done, running, failed or waiting.
struct StepMark: View {
    let state: String

    var body: some View {
        Group {
            switch state {
            case "done": Image(systemName: "checkmark").font(.system(size: 13, weight: .bold)).foregroundStyle(Theme.add)
            case "running": ProgressView().controlSize(.small)
            case "failed": Circle().fill(Theme.destructive).frame(width: 10, height: 10)
            default: Image(systemName: "circle").font(.system(size: 13)).foregroundStyle(Theme.dim)
            }
        }
        .frame(width: 16, height: 16)
    }
}

struct StepLine: View {
    let state: String
    let label: String
    var dim = false

    var body: some View {
        HStack(spacing: Theme.Space.s) {
            StepMark(state: state)
            Text(label).font(Theme.Font.subhead).foregroundStyle(dim ? Theme.secondary : Theme.text)
        }
        .frame(minHeight: 32)
        .padding(.horizontal, Theme.Space.xs)
    }
}
