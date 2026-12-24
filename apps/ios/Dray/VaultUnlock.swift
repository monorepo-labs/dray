import SwiftUI

// A passphrase vault's fields and its Unlock vault card (#2284, desktop `VaultUnlock.tsx`
// and the secret card's passphrase rows). apps/desktop/docs/secrets.md holds the rules.

/// The fewest characters a new passphrase takes, as the server checks it.
private let minPassphrase = 8

/// Why a new passphrase and its repeat cannot be set yet, nil where they can. The desktop's `passphraseProblem`.
func passphraseProblem(_ passphrase: String, _ again: String) -> String? {
    if passphrase.unicodeScalars.count < minPassphrase { return "At least \(minPassphrase) characters" }
    return passphrase == again ? nil : "Passphrases differ"
}

/// What an answer needs of the vault it reads or saves in: nothing, a first passphrase, or the one that opens it.
enum VaultNeed: Int {
    case none, new, unlock

    /// A saved one is read where the card says it is, the task's machine or `vault`'s; a pasted
    /// one is kept in `vault`, and touches none where it isn't kept.
    init(_ vault: VaultStatus?, task: SecretTask?, pasting: Bool, keeps: Bool) {
        if !pasting, task?.savedThere == true { self = task?.locked == true ? .unlock : .none }
        else if pasting, !keeps { self = .none }
        else if let vault, vault.locked, vault.takesPassphrase { self = .unlock }
        else { self = vault?.unset == true ? .new : .none }
    }

    /// A whole card's need: a locked vault's passphrase over a first one, since an answer carries one.
    static func of(_ needs: [VaultNeed]) -> VaultNeed { needs.max { $0.rawValue < $1.rawValue } ?? .none }
}

/// What a card's passphrase fields hold, cleared once sent.
struct PassphraseEntry {
    var passphrase = ""
    var again = ""
    /// The server refused it, which reddens the field in place of the words.
    var wrong = false

    func ready(_ need: VaultNeed) -> Bool {
        switch need {
        case .none: true
        case .new: passphraseProblem(passphrase, again) == nil
        case .unlock: !passphrase.isEmpty
        }
    }
}

/// Whether a refused answer was the passphrase's fault.
func wrongPassphrase(_ error: Error) -> Bool { error.localizedDescription.contains("wrong passphrase") }

/// A masked passphrase in the secret card's field, a lock leading it and a red mark where it was wrong.
private struct PassphraseField: View {
    let prompt: String
    var label: String?
    @Binding var text: String
    /// Why it reads as wrong, named on its red mark.
    var problem: String?
    var fill = Theme.raised
    let onSubmit: () -> Void

    var body: some View {
        HStack(spacing: Theme.Space.s) {
            Image(systemName: "lock.fill").font(.system(size: 13)).foregroundStyle(Theme.secondary).accessibilityHidden(true)
            // Not a password field's content type: no password manager offers to fill or save it.
            SecureField("", text: $text, prompt: Text(prompt).foregroundStyle(Theme.tertiary))
                .textContentType(.oneTimeCode)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .onSubmit(onSubmit)
                .font(Theme.Font.body)
                .foregroundStyle(Theme.text)
                .accessibilityLabel(label ?? prompt)
            if let problem {
                Image(systemName: "exclamationmark.circle.fill").font(.system(size: 16)).foregroundStyle(Theme.destructive)
                    .accessibilityLabel(problem)
            }
        }
        .padding(.horizontal, Theme.Space.m)
        .frame(height: 40)
        .background(fill, in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
        .overlay { if problem != nil { RoundedRectangle(cornerRadius: Theme.Radius.md, style: .continuous).strokeBorder(Theme.destructive) } }
    }
}

/// The passphrase `need` asks for, `after` beside the last field: a locked vault's, or a first one
/// over its repeat. Nothing but `after` where it asks for none.
struct PassphraseFields<After: View>: View {
    let need: VaultNeed
    @Binding var entry: PassphraseEntry
    var prompt = "Vault passphrase"
    var fill = Theme.raised
    let onSubmit: () -> Void
    @ViewBuilder var after: After
    @FocusState private var repeating: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            if need == .new {
                PassphraseField(prompt: "New passphrase", label: "New vault passphrase", text: $entry.passphrase, fill: fill) { repeating = true }
                    .submitLabel(.next)
            }
            HStack(spacing: Theme.Space.s) {
                switch need {
                case .none: EmptyView()
                case .new:
                    PassphraseField(prompt: "Repeat", label: "Repeat passphrase", text: $entry.again,
                                    problem: entry.again.isEmpty || entry.again == entry.passphrase ? nil : "Passphrases differ", fill: fill, onSubmit: onSubmit)
                        .focused($repeating)
                        .submitLabel(.send)
                case .unlock:
                    PassphraseField(prompt: prompt, label: "Vault passphrase",
                                    text: Binding(get: { entry.passphrase }, set: { entry = PassphraseEntry(passphrase: $0) }),
                                    problem: entry.wrong ? "Wrong passphrase" : nil, fill: fill, onSubmit: onSubmit)
                        .submitLabel(.send)
                }
                after
            }
            if need == .new, !entry.again.isEmpty, let problem = passphraseProblem(entry.passphrase, entry.again) {
                Text(problem).font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
            }
        }
    }
}

extension PassphraseFields where After == EmptyView {
    init(need: VaultNeed, entry: Binding<PassphraseEntry>, prompt: String = "Vault passphrase", onSubmit: @escaping () -> Void) {
        self.init(need: need, entry: entry, prompt: prompt, onSubmit: onSubmit) { EmptyView() }
    }
}

/// The fields and button that unlock `server`'s vault, or set its first passphrase where it has none.
/// A vault the OS keystore keeps takes none: its button asks the keystore again.
private struct UnlockVaultForm: View {
    @Environment(Store.self) private var store
    let server: UUID
    var fill = Theme.raised
    @State private var entry = PassphraseEntry()
    @State private var busy = false
    @State private var error: String?

    private var need: VaultNeed {
        let vault = store.vaults[server]
        return vault?.unset == true ? .new : vault?.takesPassphrase == false ? .none : .unlock
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            PassphraseFields(need: need, entry: $entry, fill: fill, onSubmit: submit) {
                Button(action: submit) {
                    HStack(spacing: 6) {
                        Image(systemName: "lock.open.fill")
                        Text(need == .new ? (busy ? "Setting…" : "Set passphrase") : busy ? "Unlocking…" : "Unlock").lineLimit(1).fixedSize()
                    }
                }
                .buttonStyle(FilledStyle())
                .disabled(!entry.ready(need))
            }
            if let error { Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive) }
        }
        .disabled(busy)
    }

    private func submit() {
        let need = need
        guard !busy, entry.ready(need) else { return }
        busy = true
        error = nil
        Task {
            do {
                try await store.unlockVault(server, passphrase: need == .none ? "" : entry.passphrase)
                entry = PassphraseEntry()
                Haptic.success()
            } catch let e {
                if need == .unlock, wrongPassphrase(e) { entry.wrong = true } else { error = sentence(e.localizedDescription) }
            }
            busy = false
        }
    }
}

/// A connected server's locked vault and what unlocks it, on its page and over its secrets. Nothing otherwise.
struct VaultLockedCard: View {
    @Environment(Store.self) private var store
    let server: UUID
    var fill = Theme.card
    var field = Theme.raised

    var body: some View {
        if store.vaultLocked(server) {
            VStack(alignment: .leading, spacing: Theme.Space.m) {
                HStack(spacing: Theme.Space.s) {
                    Image(systemName: "lock.fill").imageScale(.small)
                    Text("Vault locked")
                }
                .font(Theme.Font.body)
                .foregroundStyle(Theme.text)
                UnlockVaultForm(server: server, fill: field)
            }
            .padding(Theme.Space.l)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(fill, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
            // Its own per machine, so a passphrase typed for one is never sent to another.
            .id(server)
        }
    }
}

extension Store {
    /// Whether a connected server says its vault is locked.
    func vaultLocked(_ server: UUID) -> Bool { serverState[server] == .connected && vaults[server]?.locked == true }
}

/// An agent asked for a secret while its machine's vault was locked. Unlocking closes the card and the ask goes ahead.
struct VaultUnlockAsk: View {
    @Environment(Store.self) private var store
    let key: SessionKey
    let request: VaultUnlockRequest

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.l) {
            VStack(alignment: .leading, spacing: Theme.Space.xs) {
                HStack(alignment: .firstTextBaseline, spacing: Theme.Space.s) {
                    Image(systemName: "lock.fill").imageScale(.small)
                    Text(store.vaults[key.server]?.unset == true ? "Set vault passphrase" : "Unlock vault").fontWeight(.semibold)
                    Spacer(minLength: Theme.Space.m)
                    Text(store.name(of: key.server)).foregroundStyle(Theme.secondary).lineLimit(1)
                }
                .foregroundStyle(Theme.text)
                if let names = request.names, !names.isEmpty {
                    Text(names.joined(separator: ", ")).foregroundStyle(Theme.secondary)
                }
            }
            .font(Theme.Font.subhead)
            UnlockVaultForm(server: key.server)
        }
        .padding(Theme.Space.l)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.well, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.group, style: .continuous).strokeBorder(Theme.hairline))
    }
}
