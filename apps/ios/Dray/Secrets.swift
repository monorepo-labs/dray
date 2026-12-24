import SwiftUI

// Agents ask for tokens and passwords with `dray secret request`, never in chat
// (#1578, desktop `SecretRequest.tsx` and `SecretsSettings.tsx`). The value goes
// from the card to the session's own server, which writes it to an owner-only
// file and tells the agent the path; nothing here keeps it past the send.

/// Who a secret card or line names: a task, with its machine where it runs elsewhere.
struct SecretParty {
    let id: String
    let title: String
    var machine: String?
    /// Where the phone can open it; nil where it cannot reach the task.
    var key: SessionKey?
}

extension Store {
    /// The task on another machine a bot's card answers, openable where the chat's server shares that machine.
    func secretParty(_ task: SecretTask, chat server: UUID) -> SecretParty {
        let shared = servers.first { $0.via?.parent == server && ($0.via?.machine == task.machine || $0.name == task.machine) }
        return SecretParty(id: task.sessionId, title: task.title, machine: task.machine,
                           key: shared.map { SessionKey(server: $0.id, id: task.sessionId) })
    }
}

// MARK: The card

/// The card itself. Where the answering machine holds a saved one — by this
/// name, picked for it before, or near it — it offers that in one tap, every
/// other saved one a pick away; the agent gets it under the name it asked for.
struct SecretAsk: View {
    @Environment(Store.self) private var store
    let key: SessionKey
    let request: SecretRequest
    /// Named only where the card sits in someone else's chat: in its own, the chat is the asker.
    let asker: SecretParty?

    private enum Answer { case paste, saved, decline }

    @State private var pasting: Bool
    @State private var pick: String
    @State private var value = ""
    @State private var keep = false
    @State private var auto = false
    @State private var sending: Answer?
    @State private var error: String?
    /// The saved-secret sheet, open from ⌄: a menu of ten names is a bad read.
    @State private var choosing = false
    @State private var entry = PassphraseEntry()
    /// The need the answer went out with: the vault opens before the card closes, and it must not redraw.
    @State private var sent: VaultNeed?

    init(key: SessionKey, request: SecretRequest, asker: SecretParty? = nil) {
        self.key = key
        self.request = request
        self.asker = asker
        _pasting = State(initialValue: request.closest == nil)
        _pick = State(initialValue: request.closest ?? request.savedNames?.first ?? request.name)
    }

    private var who: SecretParty? { asker ?? request.task.map { store.secretParty($0, chat: key.server) } }
    private var saved: [String] { request.savedNames ?? [] }
    /// Using it without asking keeps a pasted one, so Save reads as on while that is.
    private var keeps: Bool { keep || auto }
    private var busy: Bool { sending != nil }
    private var need: VaultNeed { sent ?? VaultNeed(store.vaults[key.server], task: request.task, pasting: pasting, keeps: keeps) }
    /// The saved one sits behind a locked vault: its passphrase stands in for Use saved.
    private var locked: Bool { !pasting && need == .unlock }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            VStack(alignment: .leading, spacing: 18) {
                head
                VStack(alignment: .leading, spacing: Theme.Space.m) {
                    if pasting { pasteRow } else { savedRow }
                    VStack(spacing: Theme.Space.s) {
                        if pasting {
                            option("Save to Vault", Binding(get: { keeps }, set: { keep = $0 }))
                                .disabled(auto).opacity(auto ? 0.5 : 1)
                        }
                        option("Let agents use it without asking you", $auto)
                    }
                    if need != .none, !locked {
                        PassphraseFields(need: need, entry: $entry, onSubmit: { send(pasting ? .paste : .saved) }) {
                            if pasting { share }
                        }
                    }
                    if let error {
                        Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive)
                    }
                }
            }
            .padding(.top, 14)
            .padding([.horizontal, .bottom], Theme.Space.l)
            .background(Theme.well, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: Theme.Radius.group, style: .continuous).strokeBorder(Theme.hairline))
            if pasting {
                Text(lifeLine).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).padding(.horizontal, Theme.Space.l)
            }
        }
        .disabled(busy)
        .frame(maxWidth: .infinity, alignment: .leading)
        .sheet(isPresented: $choosing) {
            NavigationStack { SavedSecretPicker(names: saved, machine: store.name(of: key.server), pick: $pick) }
                .presentationDetents([.medium, .large])
        }
    }

    private var head: some View {
        SecretHead(who: who, title: request.label ?? request.name, locked: locked, reason: request.reason, url: request.url) { send(.decline) }
    }

    private var pasteRow: some View {
        HStack(spacing: Theme.Space.s) {
            if request.closest != nil {
                Button { withAnimation(Theme.motion) { pasting = false } } label: { Image(systemName: "arrow.left") }
                    .buttonStyle(IconButtonStyle())
                    .padding(.leading, -Theme.Space.s)
                    .accessibilityLabel("Use saved")
            }
            // Not a password field's content type: no password manager offers to fill or save it.
            SecureField("", text: $value, prompt: Text("Paste the value").foregroundStyle(Theme.tertiary))
                .textContentType(.oneTimeCode)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.send)
                .onSubmit { send(.paste) }
                .font(Theme.Font.body)
                .foregroundStyle(Theme.text)
                .padding(.horizontal, Theme.Space.m)
                .frame(height: 40)
                .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
                .accessibilityLabel(request.label ?? request.name)
            // A passphrase goes out with it, so Share follows that field instead.
            if need == .none { share }
        }
    }

    private var share: some View {
        Button { send(.paste) } label: {
            HStack(spacing: 6) {
                Image(systemName: "checkmark.shield.fill")
                Text(sending == .paste ? "Sharing…" : "Share")
            }
        }
        .buttonStyle(FilledStyle())
        .disabled(busy || !entry.ready(need) || value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    @ViewBuilder private var savedRow: some View {
        if locked {
            // The title names what was asked for, so another name is said before it is shared.
            if pick != request.name || request.closest != request.name {
                SavedPick(pick: pick, picker: saved.count > 1) { choosing = true }
            }
            PassphraseFields(need: need, entry: $entry, prompt: "Passphrase") { send(.saved) }
            HStack(spacing: Theme.Space.s) {
                Button { send(.saved) } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "lock.open.fill")
                        Text(sending == .saved ? "Unlocking…" : "Unlock and share").lineLimit(1)
                    }
                }
                .buttonStyle(FilledStyle())
                .disabled(busy || !entry.ready(need))
                pasteNew
            }
        } else {
            // Side by side where it fits; a long name puts Paste a new one under it.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: Theme.Space.s) { useSaved; pasteNew }
                VStack(alignment: .leading, spacing: Theme.Space.s) { useSaved; pasteNew }
            }
        }
    }

    private var useSaved: some View {
        let picker = saved.count > 1
        return HStack(spacing: 2) {
            Button { send(.saved) } label: {
                HStack(spacing: 6) {
                    Image(systemName: "key.fill")
                    (Text("Use saved ") + Text(pick).monospaced()).lineLimit(1)
                }
            }
            .buttonStyle(FilledStyle(trailing: picker ? 0 : Theme.Radius.md))
            .disabled(!entry.ready(need))
            if picker {
                Button { choosing = true } label: { Image(systemName: "chevron.down") }
                    .buttonStyle(FilledStyle(leading: 0, width: 36))
                    .accessibilityLabel("Pick another saved secret")
            }
        }
    }

    private var pasteNew: some View {
        Button("Paste a new one") { withAnimation(Theme.motion) { pasting = true } }
            .font(Theme.Font.subhead)
            .foregroundStyle(Theme.secondary)
            .buttonStyle(RowButtonStyle())
            .frame(height: 40)
            .padding(.horizontal, Theme.Space.s)
    }

    private func option(_ label: String, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) { Text(label).font(Theme.Font.subhead).foregroundStyle(Theme.secondary) }
            .toggleStyle(SwitchStyle())
    }

    private var lifeLine: String { secretLifeLine(keeps: keeps, task: request.task) }

    private func send(_ answer: Answer) {
        let pasted = value.trimmingCharacters(in: .whitespacesAndNewlines)
        let need = need
        guard sending == nil, answer != .paste || !pasted.isEmpty, answer == .decline || entry.ready(need) else { return }
        sending = answer
        sent = need
        error = nil
        Task {
            do {
                try await store.answerSecret(key, requestId: request.requestId,
                                             value: answer == .paste ? pasted : nil,
                                             keep: answer == .paste && keeps, useSaved: answer == .saved,
                                             always: answer != .decline && auto, from: answer == .saved ? pick : nil,
                                             passphrase: answer == .decline || need == .none ? nil : entry.passphrase)
                value = ""
                entry = PassphraseEntry()
                answer == .decline ? Haptic.tap() : Haptic.success()
            } catch let e {
                if answer != .decline, need == .unlock, wrongPassphrase(e) { entry.wrong = true } else { error = sentence(e.localizedDescription) }
                sending = nil
                sent = nil
            }
        }
    }

}

/// Shaped like the field it stands in for: the saved one a card sends. ⌄ where there is another to pick.
private struct SavedPick: View {
    let pick: String
    let picker: Bool
    let choose: () -> Void

    var body: some View {
        Button(action: choose) {
            HStack(spacing: 6) {
                Image(systemName: "key.fill").font(.system(size: 13))
                (Text("Use saved ") + Text(pick).monospaced()).lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if picker { Image(systemName: "chevron.down").font(.system(size: 12, weight: .semibold)).foregroundStyle(Theme.secondary) }
            }
            .font(Theme.Font.subhead)
            .foregroundStyle(Theme.text)
            .padding(.horizontal, Theme.Space.m)
            .frame(height: 40)
            .overlay(RoundedRectangle(cornerRadius: Theme.Radius.md, style: .continuous).strokeBorder(Theme.border))
        }
        .buttonStyle(RowButtonStyle())
        .allowsHitTesting(picker)
        .accessibilityLabel(picker ? "Use saved \(pick), or pick another" : "Use saved \(pick)")
    }
}

/// What happens to a pasted value, as the server does it: deleted after a day unless
/// saved, and a relayed task always gets that day-long copy on its own machine. `nil`
/// is a grouped card keeping some and not others.
/// "Out of chat and logs" and no more: the agent can read the file, so it could print it.
private func secretLifeLine(keeps: Bool?, task: SecretTask?) -> String {
    let out = "Kept out of chat and logs."
    if let task { return "\(out) On \(task.machine) for 24 hours or until it restarts." }
    guard let keeps else { return "\(out) Unsaved ones go in 24 hours or on a restart." }
    return keeps ? "\(out) Saved on this machine." : "\(out) Gone in 24 hours or on a restart."
}

/// A secret card's top: who asks where it sits in someone else's chat, the title
/// with Decline beside it, the reason and the page to get the value from.
private struct SecretHead: View {
    @Environment(\.openTask) private var openTask
    let who: SecretParty?
    var icon = "key.fill"
    let title: String
    /// A lock beside the title: the saved one it offers is behind it.
    var locked = false
    let reason: String
    let url: String?
    let onDecline: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.m) {
            if let who {
                HStack(spacing: Theme.Space.m) {
                    Button { who.key.map { openTask?($0) } } label: {
                        HStack(spacing: 6) {
                            BotFace(seed: who.id, size: 16)
                            Text(who.title).lineLimit(1)
                            if let machine = who.machine { MachineMark(machine: machine) }
                        }
                        .font(Theme.Font.subhead)
                        .foregroundStyle(Theme.secondary)
                    }
                    .buttonStyle(RowButtonStyle())
                    .disabled(who.key == nil || openTask == nil)
                    Spacer(minLength: 0)
                    decline
                }
            }
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .firstTextBaseline, spacing: Theme.Space.m) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Image(systemName: icon).imageScale(.small)
                        Text(title).fontWeight(.semibold)
                        if locked {
                            Image(systemName: "lock.fill").imageScale(.small).foregroundStyle(Theme.secondary).accessibilityLabel("Vault locked")
                        }
                    }
                    .font(Theme.Font.subhead)
                    .foregroundStyle(Theme.text)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if who == nil { decline }
                }
                Text(reason).font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                // The system browser: the session's own could be driven by the agent.
                if let url = url.flatMap(URL.init(string:)) {
                    Link(destination: url) {
                        HStack(spacing: Theme.Space.xs) {
                            Image(systemName: "arrow.up.right").imageScale(.small)
                            Text(host(url)).lineLimit(1).truncationMode(.middle)
                        }
                        .font(Theme.Font.subhead)
                        .foregroundStyle(Theme.text)
                    }
                }
            }
        }
    }

    private var decline: some View {
        Button(action: onDecline) {
            Image(systemName: "xmark")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(Theme.tertiary)
                .frame(width: 28, height: 28)
        }
        .buttonStyle(RowButtonStyle())
        // Its 28pt box rides the title's 20pt line, centred on it.
        .padding(.vertical, -4)
        .accessibilityLabel("Decline")
    }

    private func host(_ url: URL) -> String {
        guard let h = url.host() else { return url.absoluteString }
        return url.path() == "/" || url.path().isEmpty ? h : h + url.path()
    }
}

// MARK: Sign in

/// An agent asking the reader to sign in somewhere with `dray secret signin` (desktop
/// `SignInRequest.tsx`): the secret card's shell with Open and Done in place of a field.
/// A device code sits big in a tile, copied by a tap on it or Copy; a page that shows a
/// code to paste back gets two steps instead, Open then paste and Send.
struct SignInAsk: View {
    @Environment(Store.self) private var store
    @Environment(\.openURL) private var openURL
    let key: SessionKey
    let request: SecretRequest
    let signIn: SignIn
    let asker: SecretParty?

    private enum Answer { case done, send, decline }

    @State private var value = ""
    @State private var sending: Answer?
    @State private var error: String?
    @State private var copied = false

    private var who: SecretParty? { asker ?? request.task.map { store.secretParty($0, chat: key.server) } }
    private var url: URL? { request.url.flatMap(URL.init(string:)) }
    private var host: String { url?.host()?.replacing(/^www\./, with: "") ?? request.url ?? "" }
    private var busy: Bool { sending != nil }
    private var pasted: String { value.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            SecretHead(who: who, icon: "arrow.right.to.line", title: "Sign in to \(signIn.service)",
                       reason: request.reason, url: nil) { send(.decline) }
            if signIn.paste == true {
                steps
            } else if let code = signIn.code {
                VStack(spacing: Theme.Space.m) { codeTile(code); actions }
            } else {
                actions
            }
            if let error {
                Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive)
                    .padding(.horizontal, signIn.paste == true ? Theme.Space.m : 0)
                    .padding(.bottom, signIn.paste == true ? Theme.Space.m : 0)
                    .padding(.top, signIn.paste == true ? -6 : 0)
            }
        }
        .padding(.top, 14)
        .padding(.horizontal, Theme.Space.l)
        // The steps tile sits as far off the card's foot as off its sides.
        .padding(.bottom, signIn.paste == true ? Theme.Space.l - Theme.Space.m : Theme.Space.l)
        .background(Theme.well, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.group, style: .continuous).strokeBorder(Theme.hairline))
        .disabled(busy)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// Open over Done, each the card's width: the host is the agent's to name, so it
    /// shows whole, wrapping rather than cut, and a long subdomain can't hide the site.
    private var actions: some View {
        VStack(spacing: Theme.Space.s) { openButton; doneButton }
    }

    private var openButton: some View {
        Button(action: openLink) {
            HStack(spacing: 6) {
                Image(systemName: "arrow.up.right").imageScale(.small)
                Text("Open \(host)").multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 10)
        }
        .buttonStyle(FilledStyle(fill: Theme.raised, ink: Theme.text))
    }

    private var doneButton: some View {
        Button { send(.done) } label: {
            HStack(spacing: 6) {
                Image(systemName: "checkmark")
                Text(sending == .done ? "Done…" : "Done")
            }
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(FilledStyle())
    }

    private func codeTile(_ code: String) -> some View {
        HStack(spacing: Theme.Space.s) {
            // Holds the code centred against Copy on the other side.
            Color.clear.frame(width: 40, height: 40)
            Button { copy(code) } label: {
                Text(code)
                    .font(.system(size: 22, weight: .medium).monospacedDigit())
                    .tracking(1.3)
                    .foregroundStyle(Theme.text)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(RowButtonStyle())
            .accessibilityLabel("Copy \(code)")
            Button { copy(code) } label: { Image(systemName: copied ? "checkmark" : "doc.on.doc") }
                .buttonStyle(FilledStyle(width: 40, fill: Theme.raised, ink: Theme.text))
                .accessibilityLabel(copied ? "Copied" : "Copy")
        }
        .padding(Theme.Space.s)
        .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.lg, style: .continuous))
    }

    /// Two rows on one tile 4pt in from the card's edge, as the grouped secret card's are.
    private var steps: some View {
        VStack(spacing: 0) {
            HStack(spacing: Theme.Space.s) {
                step(1)
                Text(host).font(Theme.Font.subhead).foregroundStyle(Theme.text)
                    .lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button(action: openLink) {
                    HStack(spacing: 6) {
                        Image(systemName: "arrow.up.right").imageScale(.small)
                        Text("Open")
                    }
                }
                .buttonStyle(FilledStyle(fill: Theme.raised, ink: Theme.text))
            }
            .padding(Theme.Space.s)
            .padding(.leading, Theme.Space.xs)
            Theme.well.frame(height: 1)
            HStack(spacing: Theme.Space.s) {
                step(2)
                // Hidden like a secret's value: it signs the agent in, so it must not show in a screen share.
                SecureField("", text: $value, prompt: Text("Paste the code").foregroundStyle(Theme.tertiary))
                    .textContentType(.oneTimeCode)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.send)
                    .onSubmit { send(.send) }
                    .font(Theme.Font.body)
                    .foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.Space.m)
                    .frame(height: 40)
                    .background(Theme.well, in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
                    .accessibilityLabel("Code from \(signIn.service)")
                Button { send(.send) } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark")
                        Text(sending == .send ? "Sending…" : "Send")
                    }
                }
                .buttonStyle(FilledStyle())
                .disabled(pasted.isEmpty)
            }
            .padding(Theme.Space.s)
            .padding(.leading, Theme.Space.xs)
        }
        .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.lg, style: .continuous))
        .padding(.horizontal, -Theme.Space.m)
    }

    /// A step's number: greys, no white.
    private func step(_ n: Int) -> some View {
        Text("\(n)")
            .font(Theme.Font.footnoteMedium)
            .foregroundStyle(Theme.secondary)
            .frame(width: 20, height: 20)
            .background(Theme.text.opacity(0.08), in: Circle())
            .accessibilityHidden(true)
    }

    /// The system browser: the session's own could be driven by the agent.
    private func openLink() {
        if let url { openURL(url) } else { error = "Couldn't open \(host)" }
    }

    private func copy(_ code: String) {
        UIPasteboard.general.string = code
        Haptic.tap()
        withAnimation(Theme.motion) { copied = true }
    }

    private func send(_ answer: Answer) {
        guard sending == nil, answer != .send || !pasted.isEmpty else { return }
        sending = answer
        error = nil
        var reply: [String: JSON] = ["requestId": .string(request.requestId)]
        if answer == .done { reply["done"] = .bool(true) }
        if answer == .send { reply["value"] = .string(pasted) }
        Task {
            do {
                try await store.answerSecrets(key, [reply])
                value = ""
                answer == .decline ? Haptic.tap() : Haptic.success()
            } catch let e {
                error = sentence(e.localizedDescription)
                sending = nil
            }
        }
    }
}

// MARK: Several in one card

/// Several names one `dray secret request` asked together, like an account id beside
/// its key (desktop `SecretGroupRequest`): a row each with its field, Save to Vault and
/// Auto, one Share, and the card's × declining it all. Each row still answers its own
/// ask, and the agent hears of them all in one prompt.
struct SecretGroupAsk: View {
    @Environment(Store.self) private var store
    let key: SessionKey
    /// The group's open asks, in the order asked.
    let asks: [SecretRequest]
    let asker: SecretParty?

    private struct Field {
        var pasting: Bool
        var pick: String
        var value = ""
        var keep = false
        var auto = false
        var declined = false

        init(_ ask: SecretRequest) {
            pasting = ask.closest == nil
            pick = ask.closest ?? ask.savedNames?.first ?? ask.name
        }

        var keeps: Bool { keep || auto }
        var filled: Bool { !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    /// Keyed by request id: a field answered elsewhere leaves, a late relayed one arrives.
    @State private var fields: [String: Field] = [:]
    @State private var sending: Bool?
    @State private var error: String?
    /// The request id whose saved-secret sheet is open.
    @State private var choosing: String?
    @State private var entry = PassphraseEntry()
    /// The need the answer went out with, as the single card keeps it.
    @State private var sent: VaultNeed?
    @FocusState private var focus: String?

    private var first: SecretRequest { asks[0] }
    private var who: SecretParty? { asker ?? first.task.map { store.secretParty($0, chat: key.server) } }
    private var busy: Bool { sending != nil }
    private var open: [SecretRequest] { asks.filter { !field($0).declined } }
    private var pasted: [SecretRequest] { open.filter { field($0).pasting } }
    /// A declined row goes out with Share, so every row declined leaves nothing to share.
    private var ready: Bool { !open.isEmpty && pasted.allSatisfy { field($0).filled } && entry.ready(need) }
    private var need: VaultNeed {
        sent ?? .of(open.map { VaultNeed(store.vaults[key.server], task: $0.task, pasting: field($0).pasting, keeps: field($0).keeps) })
    }

    private func field(_ ask: SecretRequest) -> Field { fields[ask.requestId] ?? Field(ask) }

    private func binding(_ ask: SecretRequest) -> Binding<Field> {
        Binding(get: { field(ask) }, set: { fields[ask.requestId] = $0 })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            VStack(alignment: .leading, spacing: Theme.Space.m) {
                SecretHead(who: who, title: first.label ?? "\(asks.count) secrets", reason: first.reason, url: first.url) { send(decline: true) }
                // Rows on one tile 4pt in from the card's edge, split by the card's own fill.
                VStack(spacing: 0) {
                    ForEach(Array(asks.enumerated()), id: \.element.requestId) { i, ask in
                        if i > 0 { Theme.well.frame(height: 1) }
                        row(ask)
                    }
                }
                .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.lg, style: .continuous))
                .padding(.horizontal, -Theme.Space.m)
                .padding(.top, 2)
                if need != .none { PassphraseFields(need: need, entry: $entry) { send(decline: false) } }
                Button { send(decline: false) } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark.shield.fill")
                        Text(sending == false ? "Sharing…" : "Share")
                    }
                    // Idiom, not size class: the iPad's detail column can report compact.
                    .frame(maxWidth: UIDevice.current.userInterfaceIdiom == .phone ? .infinity : nil)
                }
                .buttonStyle(FilledStyle())
                .disabled(busy || !ready)
                if let error {
                    Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive)
                }
            }
            .padding(.top, 14)
            .padding([.horizontal, .bottom], Theme.Space.l)
            .background(Theme.well, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: Theme.Radius.group, style: .continuous).strokeBorder(Theme.hairline))
            if !pasted.isEmpty {
                let kept = pasted.filter { field($0).keeps }.count
                Text(secretLifeLine(keeps: kept == 0 ? false : kept == pasted.count ? true : nil, task: first.task))
                    .font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).padding(.horizontal, Theme.Space.l)
            }
        }
        .disabled(busy)
        .frame(maxWidth: .infinity, alignment: .leading)
        .sheet(isPresented: Binding(get: { choosing != nil }, set: { if !$0 { choosing = nil } })) {
            if let ask = asks.first(where: { $0.requestId == choosing }) {
                NavigationStack {
                    SavedSecretPicker(names: ask.savedNames ?? [], machine: store.name(of: key.server), pick: binding(ask).pick)
                }
                .presentationDetents([.medium, .large])
            }
        }
    }

    /// One secret: its name with a way between pasting and a saved one, and its own
    /// decline; then the field with Save to Vault and Auto. A declined row folds to its
    /// name, struck, with Undo, and nothing goes out until Share.
    private func row(_ ask: SecretRequest) -> some View {
        let f = binding(ask)
        let canUseSaved = ask.closest != nil
        return VStack(alignment: .leading, spacing: Theme.Space.s) {
            HStack(spacing: Theme.Space.s) {
                Text(ask.name)
                    .font(Theme.Font.subhead).monospaced()
                    .foregroundStyle(f.wrappedValue.declined ? Theme.tertiary : Theme.text)
                    .strikethrough(f.wrappedValue.declined, color: Theme.tertiary)
                    .lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if f.wrappedValue.declined {
                    small("Undo") { f.wrappedValue.declined = false }
                } else {
                    if canUseSaved {
                        small(f.wrappedValue.pasting ? "Use saved" : "Paste a new one") { f.wrappedValue.pasting.toggle() }
                    }
                    Button {
                        // Its value goes with it.
                        withAnimation(Theme.motion) {
                            f.wrappedValue.declined = true
                            f.wrappedValue.value = ""
                        }
                    } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(Theme.tertiary)
                            .frame(width: 28, height: 28)
                    }
                    .buttonStyle(RowButtonStyle())
                    .padding(.vertical, -4)
                    .padding(.trailing, -6)
                    .accessibilityLabel("Decline \(ask.name)")
                }
            }
            if !f.wrappedValue.declined {
                HStack(spacing: Theme.Space.s) {
                    if f.wrappedValue.pasting { paste(ask, f) } else { SavedPick(pick: f.wrappedValue.pick, picker: (ask.savedNames ?? []).count > 1) { choosing = ask.requestId } }
                    if f.wrappedValue.pasting {
                        IconToggle(on: f.wrappedValue.keeps, label: "Save to Vault") { f.wrappedValue.keep.toggle() } icon: {
                            Image(systemName: "lock.fill").font(.system(size: 14))
                        }
                        .disabled(f.wrappedValue.auto)
                    }
                    IconToggle(on: f.wrappedValue.auto, label: "Let agents use it without asking you") { f.wrappedValue.auto.toggle() } icon: {
                        NewBotGlyph().fill(style: FillStyle(eoFill: true)).frame(width: 16, height: 16)
                    }
                }
                .padding(.bottom, Theme.Space.xs)
            }
        }
        .padding(.horizontal, Theme.Space.m)
        .padding(.vertical, Theme.Space.s + 2)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func paste(_ ask: SecretRequest, _ f: Binding<Field>) -> some View {
        // Not a password field's content type: no password manager offers to fill or save it.
        SecureField("", text: f.value, prompt: Text("Paste the value").foregroundStyle(Theme.tertiary))
            .textContentType(.oneTimeCode)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .submitLabel(.next)
            .focused($focus, equals: ask.requestId)
            .onSubmit { send(decline: false) }
            .font(Theme.Font.body)
            .foregroundStyle(Theme.text)
            .padding(.horizontal, Theme.Space.m)
            .frame(height: 40)
            .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
            .accessibilityLabel(ask.name)
    }

    private func small(_ title: String, _ action: @escaping () -> Void) -> some View {
        Button { withAnimation(Theme.motion, action) } label: {
            Text(title).font(Theme.Font.footnote).foregroundStyle(Theme.secondary).frame(height: 28)
        }
        .buttonStyle(RowButtonStyle())
        .padding(.vertical, -4)
    }

    private func send(decline: Bool) {
        guard sending == nil else { return }
        let need = need
        if !decline {
            // Return in a field with another still empty goes on to that one.
            if let empty = pasted.first(where: { !field($0).filled }) {
                focus = empty.requestId
                return
            }
            guard ready else { return }
        }
        sending = decline
        sent = need
        error = nil
        let answers: [[String: JSON]] = asks.map { ask in
            let f = field(ask)
            let id = JSON.string(ask.requestId)
            if decline || f.declined { return ["requestId": id] }
            if !f.pasting { return ["requestId": id, "useSaved": .bool(true), "always": .bool(f.auto), "from": .string(f.pick)] }
            return ["requestId": id, "value": .string(f.value.trimmingCharacters(in: .whitespacesAndNewlines)),
                    "keep": .bool(f.keeps), "always": .bool(f.auto)]
        }
        Task {
            do {
                try await store.answerSecrets(key, answers, passphrase: decline || need == .none ? nil : entry.passphrase)
                for id in fields.keys { fields[id]?.value = "" }
                entry = PassphraseEntry()
                decline ? Haptic.tap() : Haptic.success()
            } catch let e {
                if !decline, need == .unlock, wrongPassphrase(e) { entry.wrong = true } else { error = sentence(e.localizedDescription) }
                sending = nil
                sent = nil
            }
        }
    }
}

/// An on/off control with its icon alone, Settings' Auto toggle on the desktop: green
/// tinted on, an outline off.
private struct IconToggle<Icon: View>: View {
    let on: Bool
    let label: String
    let action: () -> Void
    @ViewBuilder let icon: Icon
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button {
            Haptic.select()
            withAnimation(Theme.motion, action)
        } label: {
            icon
                .foregroundStyle(on ? Theme.add : Theme.secondary)
                .frame(width: 40, height: 40)
                .background(on ? Theme.add.opacity(0.15) : .clear, in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
                .overlay {
                    if !on { RoundedRectangle(cornerRadius: Theme.Radius.md, style: .continuous).strokeBorder(Theme.border) }
                }
                .opacity(enabled ? 1 : 0.5)
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityLabel(label)
        .accessibilityValue(on ? "On" : "Off")
        .accessibilityAddTraits(.isToggle)
    }
}

/// The desktop sidebar's New bot glyph on its 16pt grid: a soft square with two eyes
/// cut out. Fill it even-odd.
struct NewBotGlyph: Shape {
    func path(in r: CGRect) -> Path {
        let s = r.width / 16
        func box(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> CGRect {
            CGRect(x: r.minX + x * s, y: r.minY + y * s, width: w * s, height: h * s)
        }
        var p = Path()
        p.addRoundedRect(in: box(1.75, 2.25, 12.5, 11.5), cornerSize: CGSize(width: 5 * s, height: 5 * s), style: .continuous)
        // The desktop's 2pt strokes with 1.8 round caps, as capsules.
        for x in [6.25, 9.75] {
            p.addRoundedRect(in: box(x - 0.9, 6.0, 1.8, 3.8), cornerSize: CGSize(width: 0.9 * s, height: 0.9 * s))
        }
        return p
    }
}

/// Past this many saved secrets the picker sheet gets a search field.
let secretSearchAfter = 6

/// Every secret saved on the answering machine, as a list rather than a menu: a
/// vault of ten names read badly in one. A tap picks it for Use saved and closes.
private struct SavedSecretPicker: View {
    let names: [String]
    let machine: String
    @Binding var pick: String
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let shown = query.isEmpty ? names : names.filter { $0.localizedCaseInsensitiveContains(query) }
        let list = List {
            Section("Saved on \(machine)") {
                ForEach(shown, id: \.self) { name in
                    Button {
                        pick = name
                        Haptic.select()
                        dismiss()
                    } label: {
                        HStack {
                            Text(name).monospaced().foregroundStyle(Theme.text).lineLimit(1).truncationMode(.middle)
                            Spacer()
                            if name == pick {
                                Image(systemName: "checkmark").font(.system(size: 14, weight: .semibold)).foregroundStyle(Theme.text)
                            }
                        }
                        .font(Theme.Font.body)
                    }
                    .accessibilityAddTraits(name == pick ? .isSelected : [])
                }
                if shown.isEmpty { Text("No secret matches").foregroundStyle(Theme.secondary) }
            }
        }
        .themedList()
        .navigationTitle("Saved secrets")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        if names.count > secretSearchAfter {
            list.searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search secrets")
        } else {
            list
        }
    }
}

/// The card's answer buttons: the filled near-white, 40pt, at full strength even
/// while it waits on a value. `leading`/`trailing` square the corners where two meet.
struct FilledStyle: ButtonStyle {
    var leading = Theme.Radius.md
    var trailing = Theme.Radius.md
    var width: CGFloat?
    /// `Theme.raised` and `Theme.text` for the sign-in card's Open, its second action.
    var fill = Theme.primary
    var ink = Theme.onPrimary

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Theme.Font.pill)
            .foregroundStyle(ink)
            .padding(.horizontal, width == nil ? 14 : 0)
            .frame(width: width)
            .frame(minHeight: 40)
            .background(fill, in: UnevenRoundedRectangle(
                topLeadingRadius: leading, bottomLeadingRadius: leading,
                bottomTrailingRadius: trailing, topTrailingRadius: trailing, style: .continuous))
            .contentShape(.rect)
            .pressed(configuration.isPressed)
    }
}

/// The desktop's server mark beside a task on another machine, with the machine's name.
private struct MachineMark: View {
    let machine: String

    var body: some View {
        HStack(spacing: 3) {
            ServerGlyph().fill(Theme.tertiary, style: FillStyle(eoFill: true)).frame(width: 11, height: 11)
            Text(machine).foregroundStyle(Theme.tertiary).lineLimit(1)
        }
    }
}

// MARK: Lines

/// A closed secret card, in the words and size of "Started a new task": what happened
/// and who to, never the value or where it went. Also a task's note that it asked its bot.
struct SecretLine: View {
    @Environment(Store.self) private var store
    @Environment(\.openTask) private var openTask
    @Environment(\.openSession) private var openSession
    /// The session it was logged in.
    let key: SessionKey
    let event: AgentEvent

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: signIn == nil ? "key.fill" : "arrow.right.to.line").imageScale(.small)
            words
        }
        .font(Theme.Font.subhead)
        .foregroundStyle(Theme.tertiary)
        .lineLimit(1)
    }

    private var signIn: String? {
        switch event.payload {
        case .secretAnswered(let a): a.signIn
        case .secretRequested(let r): r.signIn?.service
        default: nil
        }
    }

    @ViewBuilder private var words: some View {
        switch event.payload {
        case .secretAnswered(let a):
            let chip = a.task.map { store.secretParty($0, chat: key.server) }
            if let service = a.signIn {
                Text(a.outcome == "declined" ? "Declined to sign in to \(service)\(chip == nil ? "" : " for")"
                     : a.outcome == "signed_in" ? "Signed in to \(service)\(chip == nil ? "" : " for")"
                     : "Sent the \(service) sign-in code\(chip == nil ? "" : " to")")
            } else if a.outcome == "declined" {
                Text("Declined ") + Text(a.name).monospaced() + Text(chip == nil ? "" : " for")
            } else if chip != nil {
                Text("Sent ") + Text(a.name).monospaced() + Text(" to")
            } else if a.outcome == "used" {
                Text("Used saved ") + Text(a.name).monospaced() + Text(a.auto == true ? " without asking" : "")
            } else {
                Text("Saved ") + Text(a.name).monospaced() + Text(a.kept == true ? " on this machine" : " for 24 hours")
            }
            if let chip {
                Button { chip.key.map { openTask?($0) } } label: { Chip(seed: chip.id, title: chip.title) }
                    .buttonStyle(.plain)
                    .disabled(chip.key == nil)
                if let machine = chip.machine { MachineMark(machine: machine) }
            }
        case .secretRequested(let r):
            let bot = store.botOf(key)
            let chat = bot.flatMap { b in store.servers.lazy.compactMap { s in store.botChat(s.id, b).last }.first }
            Text("Asked")
            if let bot {
                Button { chat.map { openSession?($0) } } label: { Chip(seed: bot.id, avatar: bot.avatar, title: bot.name) }
                    .buttonStyle(.plain)
                    .disabled(chat == nil)
            } else {
                Text("its bot")
            }
            if let service = r.signIn?.service {
                Text("to sign in to \(service)")
            } else {
                Text("for ") + Text(r.name).monospaced()
            }
        default:
            EmptyView()
        }
    }

    private struct Chip: View {
        let seed: String
        var avatar: BotAvatar?
        let title: String

        var body: some View {
            HStack(spacing: 5) {
                BotFace(seed: seed, avatar: avatar, size: 18)
                Text(title).foregroundStyle(Theme.text)
            }
        }
    }
}

extension AgentEvent {
    /// A secret line the chat draws: a closed card, or a task's ask of its bot elsewhere.
    var isSecretLine: Bool {
        switch payload {
        case .secretAnswered(let a): a.draws
        case .secretRequested(let r): r.bot == true
        default: false
        }
    }
}

// MARK: Settings

/// One saved secret as `list_secrets` names it: never its value.
struct SecretSummary: Decodable, Hashable, Identifiable {
    let name: String
    let modified: String
    let always: Bool?
    var id: String { name }
}

/// Saved secrets on one machine at a time, picked at the top. A value is written
/// here and never read back: the server answers names alone.
struct SecretsSettings: View {
    @Environment(Store.self) private var store
    @State private var picked: UUID?
    @State private var secrets: [SecretSummary]?
    @State private var error: String?
    /// The sheet open: no secret adds, a secret replaces that one.
    @State private var editing: Editing?
    @State private var deleting: SecretSummary?

    struct Editing: Identifiable {
        var secret: SecretSummary?
        var id: String { secret?.name ?? "" }
    }

    private var machines: [Server] { store.live.filter { store.serverState[$0.id] == .connected } }
    /// A machine that went away takes the pick back to the first.
    private var server: UUID? { machines.first { $0.id == picked }?.id ?? machines.first?.id }
    /// Names still list; nothing can be saved, read or changed until it is unlocked.
    private var locked: Bool { server.map(store.vaultLocked) ?? false }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: Theme.Space.s) {
                    RowGroup { machinePicker }
                    GroupLabel("Saved on each machine. Values can't be read back.").padding(.horizontal, Theme.Space.m)
                }
                if let server { VaultLockedCard(server: server, fill: Theme.raised, field: Theme.tile) }
                list
            }
            .padding(.horizontal, Theme.Space.l)
            .padding(.top, Theme.Space.m)
        }
        .background(Theme.card.ignoresSafeArea())
        .foregroundStyle(Theme.text)
        .navigationTitle("Vault")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Button { editing = Editing() } label: { Image(systemName: "plus") }
                .disabled(server == nil || locked)
                .accessibilityLabel("Add secret")
        }
        .task(id: "\(server?.uuidString ?? "")|\(store.secretsRevision)") { await read() }
        .sheet(item: $editing) { e in
            if let server { SecretSheet(server: server, secret: e.secret, saved: secrets ?? []) }
        }
        .confirmationDialog("Delete \(deleting?.name ?? "")?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                            titleVisibility: .visible, presenting: deleting) { s in
            Button("Delete", role: .destructive) { Task { await call("delete_secret", ["name": .string(s.name)]) } }
        } message: { _ in
            Text("Agents will have to ask for it again.")
        }
    }

    private var machinePicker: some View {
        Menu {
            Picker("Machine", selection: Binding(get: { server }, set: { picked = $0 })) {
                ForEach(machines) { Text($0.name).tag(Optional($0.id)) }
            }
        } label: {
            SettingsRow("Machine", value: server.map { store.name(of: $0) } ?? "None connected", trailing: "chevron.up.chevron.down")
        }
        .disabled(machines.isEmpty)
    }

    @ViewBuilder private var list: some View {
        if let error {
            Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive).padding(.horizontal, Theme.Space.xs)
        } else if let secrets, secrets.isEmpty {
            GroupLabel("None saved yet.")
        } else if let secrets {
            RowGroup {
                ForEach(Array(secrets.enumerated()), id: \.element.id) { i, s in
                    if i > 0 { RowDivider() }
                    row(s)
                }
            }
        }
    }

    private func row(_ s: SecretSummary) -> some View {
        HStack(spacing: Theme.Space.m) {
            VStack(alignment: .leading, spacing: 2) {
                Text(s.name).font(Theme.Font.body).monospaced().lineLimit(1)
                Text("Saved \(day(s.modified))").font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if !locked {
                Toggle(isOn: Binding(get: { s.always == true }, set: { on in
                    Haptic.select()
                    Task { await call("set_secret_always", ["name": .string(s.name), "on": .bool(on)]) }
                })) {
                    Text("Auto").font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                }
                .toggleStyle(SwitchStyle())
                .fixedSize()
                .accessibilityLabel("Let agents use \(s.name) without asking")
                Menu {
                    Button("Replace") { editing = Editing(secret: s) }
                    Button("Delete", role: .destructive) { deleting = s }
                } label: {
                    Image(systemName: "ellipsis").font(Theme.Font.body.font).foregroundStyle(Theme.secondary)
                        .frame(width: 32, height: 44).contentShape(.rect)
                }
                .accessibilityLabel("\(s.name) options")
            }
        }
        .padding(.leading, Theme.Space.l)
        .padding(.trailing, Theme.Space.s)
        .frame(minHeight: 60)
        .opacity(locked ? 0.5 : 1)
    }

    private func read() async {
        guard let server else { secrets = nil; return }
        do {
            secrets = try await store.call(server, "list_secrets", as: [SecretSummary].self)
            error = nil
        } catch let e {
            error = sentence(e.localizedDescription)
        }
    }

    /// A change lands as `secrets_changed`, which reads the list again.
    private func call(_ cmd: String, _ args: [String: JSON]) async {
        guard let server else { return }
        do { _ = try await store.call(server, cmd, args, as: JSON.self) } catch let e { error = sentence(e.localizedDescription) }
    }

    private func day(_ iso: String) -> String {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd"
        f.locale = Locale(identifier: "en_US_POSIX")
        return f.date(from: String(iso.prefix(10)))?.formatted(date: .abbreviated, time: .omitted) ?? ""
    }
}

/// Adds a secret, or replaces `secret`'s value with its name fixed. Auto is set after
/// the value lands, since the server only takes it for a saved name.
private struct SecretSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let server: UUID
    let secret: SecretSummary?
    let saved: [SecretSummary]
    @State private var newName = ""
    @State private var value = ""
    @State private var auto: Bool
    @State private var busy = false
    @State private var error: String?
    @State private var entry = PassphraseEntry()
    @FocusState private var focus: Field?

    private enum Field { case name, value, passphrase, again }

    init(server: UUID, secret: SecretSummary?, saved: [SecretSummary]) {
        self.server = server
        self.secret = secret
        self.saved = saved
        _auto = State(initialValue: secret?.always == true)
    }

    private var replacing: Bool { secret != nil }
    private var name: String { secret?.name ?? newName.trimmingCharacters(in: .whitespaces) }
    private var nameOk: Bool { name.wholeMatch(of: /[A-Za-z_][A-Za-z0-9_]{0,63}/) != nil }
    /// Adding under a saved name overwrites it, which the reader should know.
    private var existing: SecretSummary? { saved.first { $0.name == name } }
    private var filled: Bool { !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    /// A passphrase vault's first save sets its passphrase.
    private var need: VaultNeed { store.vaults[server]?.unset == true ? .new : .none }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.xl) {
                    VStack(alignment: .leading, spacing: Theme.Space.s) {
                        RowGroup(radius: Theme.Radius.group) {
                            field("Name") {
                                TextField("Name", text: replacing ? .constant(secret?.name ?? "") : $newName,
                                          prompt: Text("GITHUB_TOKEN").foregroundStyle(Theme.tertiary))
                                    .monospaced()
                                    .foregroundStyle(replacing ? Theme.secondary : Theme.text)
                                    .disabled(replacing)
                                    .focused($focus, equals: .name)
                            }
                            RowDivider(inset: 0)
                            field("Value") {
                                // Not a password's content type: no password manager offers to fill or save it.
                                SecureField("Value", text: $value, prompt: Text("Paste the value").foregroundStyle(Theme.tertiary))
                                    .textContentType(.oneTimeCode)
                                    .focused($focus, equals: .value)
                            }
                        }
                        Group {
                            if let error {
                                Text(error).foregroundStyle(Theme.destructive)
                            } else if !replacing, !newName.trimmingCharacters(in: .whitespaces).isEmpty, !nameOk {
                                Text("Letters, digits and _, like GITHUB_TOKEN.").foregroundStyle(Theme.secondary)
                            } else if !replacing, existing != nil {
                                Text("\(name) is saved already; this replaces it.").foregroundStyle(Theme.secondary)
                            } else {
                                Text("Saved on \(store.name(of: server)). Its value can't be read back.").foregroundStyle(Theme.tertiary)
                            }
                        }
                        .font(Theme.Font.footnote)
                        .padding(.horizontal, Theme.Space.xs)
                    }
                    RowGroup(radius: Theme.Radius.group) {
                        switchRow("Let agents use it without asking you", $auto)
                    }
                    if need == .new { firstPassphrase }
                }
                .padding(.horizontal, 20)
                .padding(.top, 14)
            }
            .background(Theme.card.ignoresSafeArea())
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle(replacing ? "Replace secret" : "Add secret")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? "Saving…" : replacing ? "Replace" : "Save") { Task { await save() } }
                        .fontWeight(.semibold)
                        .disabled(busy || !filled || !nameOk || !entry.ready(need))
                }
            }
            .onAppear { focus = replacing ? .value : .name }
        }
        .interactiveDismissDisabled(busy)
    }

    private var firstPassphrase: some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            GroupLabel("Vault passphrase").padding(.horizontal, Theme.Space.m)
            RowGroup(radius: Theme.Radius.group) {
                field("New", spoken: "New vault passphrase") {
                    SecureField("New", text: $entry.passphrase, prompt: Text("New passphrase").foregroundStyle(Theme.tertiary))
                        .textContentType(.oneTimeCode)
                        .focused($focus, equals: .passphrase)
                        .submitLabel(.next)
                        .onSubmit { focus = .again }
                }
                RowDivider(inset: 0)
                field("Repeat", spoken: "Repeat passphrase") {
                    SecureField("Repeat", text: $entry.again, prompt: Text("Repeat passphrase").foregroundStyle(Theme.tertiary))
                        .textContentType(.oneTimeCode)
                        .focused($focus, equals: .again)
                }
            }
            if !entry.again.isEmpty, let problem = passphraseProblem(entry.passphrase, entry.again) {
                Text(problem).font(Theme.Font.footnote).foregroundStyle(Theme.secondary).padding(.horizontal, Theme.Space.xs)
            }
        }
    }

    private func field(_ label: String, spoken: String? = nil, @ViewBuilder _ input: () -> some View) -> some View {
        HStack(spacing: Theme.Space.m) {
            Text(label).foregroundStyle(Theme.secondary).frame(width: 72, alignment: .leading)
            input()
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityLabel(spoken ?? label)
        }
        .font(Theme.Font.body)
        .padding(.horizontal, Theme.Space.l)
        .frame(minHeight: 52)
    }

    private func save() async {
        busy = true
        error = nil
        do {
            _ = try await store.call(server, "save_secret", ["name": .string(name),
                                                              "value": .string(value.trimmingCharacters(in: .whitespacesAndNewlines)),
                                                              "passphrase": need == .new ? .string(entry.passphrase) : .null], as: JSON.self)
            value = ""
            if auto != (existing?.always == true) {
                _ = try await store.call(server, "set_secret_always", ["name": .string(name), "on": .bool(auto)], as: JSON.self)
            }
            Haptic.success()
            dismiss()
        } catch let e {
            error = sentence(e.localizedDescription)
            busy = false
        }
    }
}
