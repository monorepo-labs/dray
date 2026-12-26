import SwiftUI
import UIKit

/// Where the dock is: resting under the list, or open over it.
enum DockPhase { case rest, recording, transcribing, ready }

/// The bottom of the list: the voice orb, tapped to talk, and the picks a new
/// task starts on. A tap opens the dock over the list — recording until tapped
/// again or Done, then transcribing, then the words ready to start or to add to
/// with another tap. The keyboard edits the same text in a sheet.
struct VoiceDock: View {
    @Environment(Store.self) private var store
    @Bindable var task: NewTask
    /// A task started: the list opens it.
    let started: (SessionKey) -> Void
    /// The reader opened the keyboard, the picks or the orb.
    var engaged: () -> Void = {}
    @State private var hint: String?
    @State private var confirming = false
    @State private var editing = false
    @State private var sheetTitle = "New task"
    @State private var picking = false

    private let draft = SessionKey.newSession
    private var dictation: Dictation { Dictations.shared.state(draft) }
    /// Nothing can transcribe: a text field stands where the orb would. Never mid-recording,
    /// or losing the one server that could would take Done away with the mic still on.
    private var typing: Bool { store.typesOnly && dictation == .idle }
    private var phase: DockPhase {
        if typing { return .rest }
        switch dictation {
        case .starting, .recording: return .recording
        case .transcribing: return .transcribing
        case .idle: return task.hasWork ? .ready : .rest
        }
    }
    private var open: Bool { phase != .rest }
    private var busy: Bool { phase == .recording || phase == .transcribing }
    /// Settings' pick: a server's id, or Apple's model on the phone.
    @AppStorage(Dictations.serverKey) private var dictationPick = ""
    @AppStorage(SwipeHint.key) private var swiped = 0
    /// What turns speech into words: Settings' pick, else any server that can, else Apple.
    private var transcriber: DictationEngine? { store.dictationEngine(dictationPick) }

    var body: some View {
        VStack(spacing: 0) {
            if phase == .ready, task.hasText {
                SpokenText(text: task.text) { edit() }
                    .padding(.horizontal, Theme.Space.xs)
                    .padding(.bottom, Theme.Space.xl)
                    .transition(.opacity)
            } else if open {
                Spacer(minLength: 0)
            }
            if !open, let line = hint ?? note {
                KeptNote(line: line, draft: draft)
                    .frame(minHeight: 22)
                    .padding(.bottom, 14)
                    .transition(.opacity)
            } else if !open, task.attachBlocked {
                AttachBlockedLine(task: task)
                    .frame(minHeight: 22)
                    .padding(.bottom, 14)
                    .transition(.opacity)
            } else if !open, !typing, swiped < SwipeHint.learned {
                Text(SwipeHint.line).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                    .frame(minHeight: 22)
                    .padding(.bottom, 14)
                    .transition(.opacity)
            }
            VStack(spacing: 0) {
                if typing {
                    ChatInput(placeholder: task.bot.map { "Message \($0.bot.name)" } ?? "New task", text: $task.text,
                              sending: task.sending, sendable: task.ready, send: {
                        Task { if let key = await task.start() { started(key) } }
                    }, attach: attach)
                } else {
                    if !Attachments.shared.items(draft).isEmpty {
                        AttachTray(key: draft, server: task.uploadServer).padding(.bottom, Theme.Space.xl).transition(.opacity)
                    }
                    DockOrb(draft: draft, size: open ? 120 : 76, tap: tapped)
                }
                if open {
                    actions
                        .padding(.top, Theme.Space.xl)
                        .transition(.opacity.combined(with: .move(edge: .bottom)))
                }
                VStack(alignment: typing ? .leading : .center, spacing: Theme.Space.s) {
                    place
                    picks
                }
                .padding(.top, 14)
                .typingAligned(typing)
            }
            .padding(.bottom, 30)
            .swipeUpToType(phase == .rest && !typing, edit)
        }
        .padding(.horizontal, 20)
        .padding(.top, open ? 0 : 44)
        .frame(maxWidth: .infinity, maxHeight: open ? .infinity : nil, alignment: .bottom)
        .background { backdrop.ignoresSafeArea() }
        // The container alone while typing, so the keyboard lifts the field over it.
        .ignoresSafeArea(typing ? .container : .all, edges: .bottom)
        .animation(Theme.motion, value: phase)
        .animation(Theme.motion, value: task.hasText)
        .animation(Theme.motion, value: Attachments.shared.items(draft).isEmpty)
        .modifier(KeepsUploading(key: draft, server: task.uploadServer))
        .animation(Theme.motion, value: confirming)
        .animation(Theme.motion, value: hint)
        .task(id: "\(task.server?.uuidString ?? "")|\(task.harness)") { await task.load() }
        .task(id: "\(task.server?.uuidString ?? "")|\(task.attachSlug ?? "")") {
            if let server = task.server, let slug = task.attachSlug { await task.checkAccess(server, slug) }
        }
        .sheet(isPresented: $editing) {
            TextSheet(title: sheetTitle, text: $task.text, attach: attach)
        }
        .sheet(isPresented: $picking) { RunWithSheet(task: task) }
        // A new phase asks its own question; one left up would answer the wrong one.
        .onChange(of: phase) { confirming = false }
        .onChange(of: open || editing || picking || task.hasText) { if open || editing || picking || task.hasText { engaged() } }
    }

    private var attach: AttachScope { AttachScope(key: draft, server: task.uploadServer) }

    /// The page showing through at rest, and nearly closed over the list once open.
    @ViewBuilder private var backdrop: some View {
        switch phase {
        case .rest:
            LinearGradient(stops: [.init(color: Theme.page.opacity(0), location: 0), .init(color: Theme.page, location: 0.26)],
                           startPoint: .top, endPoint: .bottom)
        case .ready:
            LinearGradient(colors: [Theme.page.opacity(0.97), Theme.page], startPoint: .top, endPoint: .bottom)
        default:
            LinearGradient(stops: [.init(color: Theme.page.opacity(0.6), location: 0), .init(color: Theme.page.opacity(0.88), location: 0.45),
                                   .init(color: Theme.page, location: 0.7)], startPoint: .top, endPoint: .bottom)
        }
    }

    /// What dictation or the last start said instead of words.
    private var note: String? { Dictations.shared.notes[draft] ?? task.failure }

    /// Tap to talk, tap again to stop: the orb is never held. A tap while it
    /// transcribes waits on that, and words ready take more on the next tap.
    private func tapped() {
        if dictation == .recording {
            Task { await Dictations.shared.stop(store, draft: draft) }
            return
        }
        guard !busy else { return }
        guard let transcriber else { return flash("Nothing can transcribe right now. Type instead.") }
        // A kept recording is the only copy of what was said; it goes by Retry or Discard, never by a new tap.
        guard Dictations.shared.kept[draft] == nil else { return }
        Dictations.shared.dismiss(draft)
        task.failure = nil
        Task { await Dictations.shared.start(store, engine: transcriber, draft: draft) }
    }

    /// The title is read once, or typing into an empty task retitles the sheet mid-word.
    /// Typing answers whatever the last dictation said, unless its recording waits on Retry.
    private func edit() {
        sheetTitle = task.hasWork ? "Edit task" : "New task"
        if Dictations.shared.kept[draft] == nil { Dictations.shared.notes[draft] = nil }
        task.failure = nil
        editing = true
    }

    private func flash(_ line: String) {
        hint = line
        Task {
            try? await Task.sleep(for: .seconds(2))
            if hint == line { hint = nil }
        }
    }

    @ViewBuilder private var actions: some View {
        VStack(spacing: Theme.Space.m) {
            if confirming {
                Text(phase == .ready ? "Discard this task?" : "Discard this recording?")
                    .font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
            } else if let note {
                HStack(spacing: Theme.Space.s) {
                    Text(note).font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                        .multilineTextAlignment(.center)
                    // The recording alone: the task's words stay.
                    if Dictations.shared.kept[draft] != nil {
                        Button("Retry") { Task { await Dictations.shared.retry(store, draft: draft) } }
                            .font(Theme.Font.subhead).foregroundStyle(Theme.text)
                        Button("Discard") { Dictations.shared.dismiss(draft) }
                            .font(Theme.Font.subhead).foregroundStyle(Theme.destructive)
                    }
                }
            } else if task.attachBlocked {
                AttachBlockedLine(task: task)
            } else if phase == .ready, Dictations.shared.heard[draft] != nil {
                // The last recording is kept until this task is started or discarded.
                Button("Transcribe again") { Task { await Dictations.shared.again(store, draft: draft) } }
                    .font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
            }
            HStack(spacing: Theme.Space.m) {
                if confirming { confirmButtons } else { mainButtons }
            }
        }
    }

    @ViewBuilder private var mainButtons: some View {
        Button("Cancel") {
            // Nothing said and nothing written: there is nothing to lose.
            if phase == .ready && !task.hasWork { return task.discard() }
            confirming = true
        }
        .buttonStyle(DockButtonStyle())
        switch phase {
        case .recording:
            Button { Task { await Dictations.shared.stop(store, draft: draft) } } label: {
                HStack(spacing: Theme.Space.s) {
                    RoundedRectangle(cornerRadius: 3).frame(width: 12, height: 12)
                    Text("Done")
                    StopTimer(since: Dictations.shared.since[draft])
                }
            }
            .buttonStyle(DockButtonStyle(kind: .primary))
            .disabled(dictation != .recording)
            .accessibilityLabel("Done")
        default:
            Button {
                Task { if let key = await task.start() { started(key) } }
            } label: {
                if task.sending { ProgressView().tint(.black) } else { Text("Start task") }
            }
            .buttonStyle(DockButtonStyle(kind: .primary))
            .disabled(phase != .ready || !task.ready)
        }
    }

    @ViewBuilder private var confirmButtons: some View {
        if phase == .ready {
            // A draft holds words alone, on the desktop too.
            if task.hasText {
                Button("Save draft") {
                    Task { if await task.saveDraft() { confirming = false } }
                }
                .buttonStyle(DockButtonStyle())
                .disabled(task.sending)
            }
            Button("Keep") { confirming = false }.buttonStyle(DockButtonStyle())
            Button("Discard") {
                task.discard()
                Haptic.tap()
            }
            .buttonStyle(DockButtonStyle(kind: .destructive))
        } else {
            Button(phase == .recording ? "Keep recording" : "Keep") { confirming = false }
                .buttonStyle(DockButtonStyle())
            Button("Discard") {
                Dictations.shared.cancel(draft)
                Haptic.tap()
            }
            .buttonStyle(DockButtonStyle(kind: .destructive))
        }
    }

    /// The machine pick, or the sandbox a task here starts on and how far its machine has got.
    private var whereLabel: String {
        let sandbox = task.sandbox.map(task.sandboxes.label)
        switch task.placing {
        case .starting?: return "Starting \(sandbox ?? "")".trimmingCharacters(in: .whitespaces)
        case .cloning?: return "Cloning"
        case nil: return task.cloning ? "Cloning" : sandbox ?? task.server.map(store.name(of:)) ?? "Machine"
        }
    }

    /// Where the task runs, each opening Run with. A line of its own, so Attach and the keyboard fit beside the model.
    private var place: some View {
        HStack(spacing: Theme.Space.l) {
            // Machine before project: the project is one the machine holds.
            Button { picking = true } label: {
                HStack(spacing: 5) {
                    if task.sandbox != nil {
                        Image(systemName: "cloud.fill").resizable().scaledToFit().frame(width: 13, height: 12)
                    } else {
                        ServerIcon().frame(width: 12, height: 12)
                    }
                    Text(whereLabel).font(Theme.Font.footnote)
                }
                .frame(height: 28)
                .contentShape(.rect)
            }
            .accessibilityLabel("Machine")
            .accessibilityValue(whereLabel)
            Button { picking = true } label: {
                HStack(spacing: 5) {
                    Image(systemName: "folder.fill").resizable().scaledToFit().frame(width: 12, height: 12)
                    Text(task.project ?? "Project").font(Theme.Font.footnote)
                }
                .frame(height: 28)
                .contentShape(.rect)
            }
            .accessibilityLabel("Project")
            .accessibilityValue(task.project ?? "")
        }
        .foregroundStyle(Theme.secondary)
        .lineLimit(1)
    }

    /// Attach, the model and its effort, which open Run with, and the keyboard.
    private var picks: some View {
        HStack(spacing: Theme.Space.l) {
            AttachButton(key: draft)
            Button { picking = true } label: {
                HStack(spacing: 5) {
                    AgentMark(harness: task.harness).frame(width: 13, height: 13)
                    Text(task.model?.label ?? "Default").font(Theme.Font.footnoteStrong).foregroundStyle(Theme.text)
                    if let effort = task.effort {
                        Text(Picks.effortLabels[effort] ?? effort).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).fixedSize()
                    }
                }
            }
            .accessibilityLabel("Model")
            if !typing {
                Button { edit() } label: {
                    Image(systemName: "keyboard").font(.system(size: 16)).pickIcon()
                }
                .disabled(busy)
                .opacity(busy ? 0.3 : 1)
                .accessibilityLabel("Keyboard")
            }
        }
        .foregroundStyle(Theme.secondary)
        .lineLimit(1)
        .frame(height: 28)
    }
}

/// The words so far, large and dim at the top of the open dock: bottom-aligned
/// so the newest is in view, faded at both ends, and a tap away from editing.
struct SpokenText: View {
    let text: String
    let edit: () -> Void

    var body: some View {
        ScrollView {
            Text(text)
                .font(Theme.Font.spoken)
                .tracking(-0.3)
                .foregroundStyle(Theme.text.opacity(0.7))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 140)
                .padding(.bottom, Theme.Space.xl)
                .contentShape(.rect)
                .onTapGesture(perform: edit)
        }
        .defaultScrollAnchor(.bottom)
        .scrollIndicators(.hidden)
        .mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 180)
                Color.black
                LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 40)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityHint("Opens it to edit")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { edit() }
    }
}

/// What dictation said instead of words, under the resting orb; Retry and
/// Discard beside it while the server never answered and the audio is kept.
struct KeptNote: View {
    @Environment(Store.self) private var store
    let line: String
    let draft: SessionKey

    var body: some View {
        HStack(spacing: Theme.Space.m) {
            Text(line).foregroundStyle(Theme.tertiary).multilineTextAlignment(.center)
            if Dictations.shared.kept[draft] != nil {
                Button("Retry") { Task { await Dictations.shared.retry(store, draft: draft) } }
                    .foregroundStyle(Theme.text)
                Button("Discard") { Dictations.shared.dismiss(draft) }
                    .foregroundStyle(Theme.destructive)
            }
        }
        .font(Theme.Font.footnote)
    }
}

/// The voice orb both docks draw: tapped to talk, tapped again to stop.
struct DockOrb: View {
    let draft: SessionKey
    let size: CGFloat
    let tap: () -> Void
    @State private var starts = 0

    var body: some View {
        let dictation = Dictations.shared.state(draft)
        // Starting to listen, the light turns once about the ball's own axis as it rises, easing out.
        KeyframeAnimator(initialValue: 0.0, trigger: starts) { turn in
            TimelineView(.animation(minimumInterval: 1 / 20, paused: dictation != .recording)) { _ in
                VoiceOrb(size: size, level: dictation == .recording ? Dictations.shared.level(draft) : 0, state: dictation, turn: turn)
            }
        } keyframes: { _ in
            MoveKeyframe(0)
            LinearKeyframe(-2 * .pi, duration: 1.2, timingCurve: .bezier(startControlPoint: UnitPoint(x: 0.2, y: 0.9), endControlPoint: UnitPoint(x: 0.3, y: 1)))
        }
        .frame(width: size, height: size)
        .onChange(of: dictation == .starting || dictation == .recording) { _, listening in if listening { starts += 1 } }
        .shadow(color: .black.opacity(0.6), radius: size > 76 ? 20 : 15, y: size > 76 ? 16 : 10)
        .contentShape(Circle())
        .onTapGesture(perform: tap)
        .accessibilityElement()
        .accessibilityLabel("Voice")
        .accessibilityHint(dictation == .recording ? "Stops recording" : "Starts recording")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { tap() }
        .accessibilityIdentifier("orb")
    }
}

/// The orb's place where no server can transcribe: a composer's field, growing
/// to five lines, with its send beside it.
struct ChatInput: View {
    let placeholder: String
    @Binding var text: String
    var sending = false
    let sendable: Bool
    let send: () -> Void
    /// A session's `/` and `@` pickers, over the field.
    var assist: AssistScope? = nil
    /// The agent's guess at the next message, drawn in the placeholder's place with a key that takes it.
    var ghost: String? = nil
    /// The draft the plus under the field attaches to.
    var attach: AttachScope? = nil
    @FocusState private var focused: Bool
    @State private var closer = KeyboardCloser()

    var body: some View {
        VStack(spacing: Theme.Space.s) {
            if let assist { Assist(scope: assist, text: $text) }
            field
        }
        // The pickers count as the field, so picking a row keeps typing going.
        .onGeometryChange(for: CGRect.self, of: { $0.frame(in: .global) }) { closer.field = $0 }
        .onChange(of: focused) { focused ? closer.install { focused = false } : closer.remove() }
        .onDisappear { closer.remove() }
    }

    private var field: some View {
        VStack(spacing: 0) {
            if let attach, !Attachments.shared.items(attach.key).isEmpty {
                AttachTray(key: attach.key, server: attach.server, fill: Theme.raised, lead: 10, trail: 10)
                    .padding(.horizontal, 10)
                    .padding(.top, 10)
            }
            words
        }
        .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.xl, style: .continuous))
        .clipShape(.rect(cornerRadius: Theme.Radius.xl, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.xl, style: .continuous).stroke(Theme.border, lineWidth: 1))
        .contentShape(.rect)
        .onTapGesture { focused = true }
    }

    private var words: some View {
        HStack(alignment: .bottom, spacing: Theme.Space.s) {
            WordsView(text: $text, lines: 5, key: attach?.key)
                .focused($focused)
                .accessibilityLabel(placeholder)
                .accessibilityIdentifier("chatInput")
                .overlay(alignment: .topLeading) {
                    if text.isEmpty {
                        Text(ghost ?? placeholder).font(Theme.Font.body).foregroundStyle(Theme.tertiary).lineLimit(1).allowsHitTesting(false).accessibilityHidden(true)
                    }
                }
                .padding(.vertical, 8)
                // Send's height, so one line sits centred beside it; more grow from the bottom.
                .frame(minHeight: 44)
                .padding(.leading, Theme.Space.l)
            if let ghost { AcceptKey { text = ghost }.padding(.vertical, Theme.Space.s) }
            Button(action: send) {
                Group {
                    if sending { ProgressView().tint(Theme.page) } else { Image(systemName: "arrow.up").font(.system(size: 16, weight: .bold)) }
                }
                .foregroundStyle(Theme.page)
                .frame(width: 32, height: 32)
                .background(Theme.text, in: Circle())
            }
            .disabled(!sendable)
            .opacity(sendable ? 1 : 0.3)
            .padding(6)
            .accessibilityLabel("Send")
        }
    }
}

/// The agent's suggested next message over the resting orb, the desktop composer's ghost text,
/// led by a sparkle. A swipe left to right, or a tap, takes it in, as Tab does there.
struct GhostLine: View {
    let text: String
    let accept: () -> Void
    /// How far a finger has carried the line right; past `reach` on release, it is taken.
    @State private var drag: CGFloat = 0
    private let reach: CGFloat = 64

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Space.s) {
            Image(systemName: "sparkle").font(.system(size: 14, weight: .semibold)).foregroundStyle(Theme.secondary)
            Text(text).font(Theme.Font.subhead).foregroundStyle(Theme.tertiary)
                .lineLimit(2).multilineTextAlignment(.leading)
        }
        .padding(Theme.Space.xs)
        .contentShape(.rect)
        .offset(x: drag)
        .opacity(1 - min(drag / reach, 1) * 0.5)
        .onTapGesture(perform: accept)
        .gesture(DragGesture(minimumDistance: 12).onChanged { g in
            guard abs(g.translation.width) > abs(g.translation.height) else { return }
            drag = max(0, g.translation.width)
        }.onEnded { g in
            if g.translation.width > reach, g.translation.width > abs(g.translation.height) { accept() }
            withAnimation(Theme.motion) { drag = 0 }
        })
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
        .accessibilityHint("Use suggestion")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { accept() }
        .accessibilityIdentifier("suggestion")
    }
}

/// The ghost's key in the field and the sheet, the desktop's Tab keycap: the sparkle the line over the orb leads with.
struct AcceptKey: View {
    let accept: () -> Void

    var body: some View {
        Button(action: accept) {
            Image(systemName: "sparkle").font(.system(size: 14, weight: .semibold)).foregroundStyle(Theme.secondary)
                .frame(width: 28, height: 28)
                .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.sm, style: .continuous))
        }
            .buttonStyle(.plain)
            .accessibilityLabel("Use suggestion")
            .accessibilityIdentifier("useSuggestion")
    }
}

/// Closes the keyboard the way Messages does: a tap anywhere but the field, or a swipe
/// down from the field's top or below it. Above, over a list or a chat, the scroll
/// view's own interactive dismissal has the swipe. On the window, beside every
/// other touch and cancelling none, so a row or button under it still works (#1196).
@MainActor private final class KeyboardCloser: NSObject, UIGestureRecognizerDelegate {
    var field: CGRect = .zero
    private var close: () -> Void = {}
    private var recognizers: [UIGestureRecognizer] = []

    func install(_ close: @escaping () -> Void) {
        self.close = close
        guard recognizers.isEmpty, let window = UIApplication.shared.connectedScenes
            .compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first else { return }
        recognizers = [UITapGestureRecognizer(target: self, action: #selector(tapped)),
                       UIPanGestureRecognizer(target: self, action: #selector(panned))]
        for r in recognizers {
            r.cancelsTouchesInView = false
            r.delegate = self
            window.addGestureRecognizer(r)
        }
    }

    func remove() {
        for r in recognizers { r.view?.removeGestureRecognizer(r) }
        recognizers = []
    }

    @objc private func tapped() { close() }

    @objc private func panned(_ pan: UIPanGestureRecognizer) {
        let moved = pan.translation(in: nil)
        if pan.state == .changed, moved.y > 16, moved.y > abs(moved.x) { close() }
    }

    func gestureRecognizer(_ r: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        let at = touch.location(in: nil)
        return r is UIPanGestureRecognizer ? at.y >= field.minY : !field.contains(at)
    }

    func gestureRecognizer(_ r: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }
}

extension View {
    /// A swipe up from the orb or below it opens the keyboard, as its button does. Beside the orb's
    /// tap rather than over it, since a finger moving that far has already failed the tap.
    func swipeUpToType(_ on: Bool, _ type: @escaping () -> Void) -> some View {
        frame(maxWidth: .infinity)
            .contentShape(.rect)
            .simultaneousGesture(DragGesture(minimumDistance: 20).onEnded { drag in
                guard -drag.translation.height > 40, -drag.translation.height > abs(drag.translation.width) else { return }
                UserDefaults.standard.set(UserDefaults.standard.integer(forKey: SwipeHint.key) + 1, forKey: SwipeHint.key)
                type()
            }, including: on ? .all : .subviews)
    }

    /// Under the text field the picks line up with its words; under the orb they centre.
    func typingAligned(_ typing: Bool) -> some View {
        frame(maxWidth: .infinity, alignment: typing ? .leading : .center)
            .padding(.leading, typing ? Theme.Space.l : 0)
    }
}

/// "Swipe up to type" sits over the resting orb until the reader has done it three times.
enum SwipeHint {
    static let key = "dock.swipedToType"
    static let learned = 3
    static let line = "Swipe up to type"
}

/// The text of a task or a reply in a short sheet over the keyboard: grabber, title, Done.
/// A task's picks and start stay on the dock; a reply can also send from here.
struct TextSheet: View {
    let title: String
    @Binding var text: String
    var send: (() -> Void)?
    /// False while dictation is still adding words: sending then would leave them behind.
    var sendable = true
    /// A session's `/` and `@` pickers, over the keyboard.
    var assist: AssistScope? = nil
    /// The agent's guess at the next message, under an empty box with a key that takes it.
    var ghost: String? = nil
    /// The draft the plus under the words attaches to.
    var attach: AttachScope? = nil
    @Environment(\.dismiss) private var dismiss
    @FocusState private var focused: Bool
    /// Dragged up to the whole screen, for a long text.
    @State private var full = false
    /// A picker or a viewer is up, which takes the keyboard without the reader being done.
    @State private var away = false
    /// The `/` and `@` rows are up and need the room.
    @State private var assisting = false

    private var attached: Bool { attach.map { !Attachments.shared.items($0.key).isEmpty } ?? false }

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                Text(title).font(Theme.Font.headline).foregroundStyle(Theme.text)
                HStack {
                    if send != nil { done }
                    Spacer()
                    if let send {
                        let off = !sendable || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !attached
                        Button(action: send) {
                            Image(systemName: "arrow.up").font(.system(size: 16, weight: .bold)).foregroundStyle(Theme.page)
                                .frame(width: 32, height: 32)
                                .background(Theme.text, in: Circle())
                        }
                        .disabled(off)
                        .opacity(off ? 0.3 : 1)
                        .accessibilityLabel("Send")
                    } else {
                        done
                    }
                }
            }
            .frame(height: 52)
            WordsView(text: $text, key: attach?.key)
                .focused($focused)
                .padding(.top, Theme.Space.xs + 8)
                .accessibilityLabel(title)
                .overlay(alignment: .topLeading) {
                    if let ghost, text.isEmpty {
                        HStack(alignment: .top, spacing: Theme.Space.s) {
                            Text(ghost).font(Theme.Font.body).foregroundStyle(Theme.tertiary)
                                .padding(.top, Theme.Space.xs + 8)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .allowsHitTesting(false)
                            AcceptKey { text = ghost }.padding(.top, Theme.Space.xs)
                        }
                    }
                }
            if let assist { Assist(scope: assist, text: $text, open: $assisting).padding(.bottom, Theme.Space.s) }
            if let attach, !assisting {
                HStack(spacing: 16) {
                    AttachButton(key: attach.key, away: $away)
                    if attached {
                        AttachTray(key: attach.key, server: attach.server, fill: Theme.raised, lead: 0, away: $away)
                    } else {
                        Spacer(minLength: 0)
                    }
                }
                .frame(minHeight: 44)
                .padding(.bottom, Theme.Space.m)
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 14)
        // The grabber and the title row: up for the whole screen, down for the short sheet again.
        .background {
            HostPan(start: .top(66)) { moved in
                if abs(moved.y) > 24, abs(moved.y) > abs(moved.x) { full = moved.y < 0 }
            }
        }
        // Short over the keyboard, as Android's is, and full height by a drag up the header. One
        // detent at a time: offered both, the sheet goes to the larger as soon as the keyboard is up.
        .presentationDetents([full ? .large : .height(attach == nil ? 260 : 266)])
        .presentationDragIndicator(.visible)
        .presentationBackground(Theme.card)
        .onAppear { focused = true }
        // A swipe down the short sheet only ever takes the keyboard: the text's interactive dismissal
        // and the sheet's own drag both stop there. Without it the short sheet has no use, so it goes too.
        .onChange(of: focused) { if !focused, !full, !away { dismiss() } }
        .onChange(of: away) { if !away { focused = true } }
    }

    private var done: some View {
        Button("Done") { dismiss() }
            .font(Theme.Font.headline)
            .foregroundStyle(Theme.text)
    }
}

/// The dock's 52pt pill buttons: raised by default, white for the one the
/// screen is for, a red tint for discarding.
struct DockButtonStyle: ButtonStyle {
    enum Kind { case plain, primary, destructive }
    var kind = Kind.plain
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Theme.Font.headline)
            .foregroundStyle(kind == .primary ? Color.black : kind == .destructive ? Theme.destructive : Theme.text)
            .frame(maxWidth: .infinity, minHeight: 52)
            .background(fill, in: Capsule())
            .opacity(enabled ? 1 : 0.3)
            .pressed(configuration.isPressed)
    }

    private var fill: Color {
        switch kind {
        case .plain: Theme.raised
        case .primary: .white
        case .destructive: Theme.destructive.opacity(0.16)
        }
    }
}

/// The elapsed time inside Done, dim against its label.
struct StopTimer: View {
    let since: Date?

    var body: some View {
        TimelineView(.periodic(from: since ?? .now, by: 1)) { context in
            let s = since.map { max(0, Int(context.date.timeIntervalSince($0))) } ?? 0
            Text(String(format: "%d:%02d", s / 60, s % 60))
                .monospacedDigit()
                .foregroundStyle(Color.black.opacity(0.45))
        }
    }
}

/// The agent's mark: the desktop's `AgentIcon`, Claude in its rust and the rest in the text's colour.
struct AgentMark: View {
    let harness: String

    var body: some View {
        if UIImage(named: "agent-" + harness) != nil {
            let mark = Image("agent-" + harness).resizable().scaledToFit()
            // The rest inherit the text's colour; `.foreground` here drew them white on a picked chip's white.
            if harness == "claude_code" { mark.foregroundStyle(Theme.claude) } else { mark }
        } else {
            Image(systemName: "sparkle").resizable().scaledToFit()
        }
    }
}

/// The desktop's `ServerFilledIcon`: two filled racks with their lights cut out.
struct ServerIcon: View {
    var body: some View {
        Canvas { ctx, size in
            ctx.scaleBy(x: size.width / 24, y: size.height / 24)
            var racks = Path()
            racks.addRoundedRect(in: CGRect(x: 1, y: 2, width: 22, height: 8.5), cornerSize: CGSize(width: 2.5, height: 2.5))
            racks.addRoundedRect(in: CGRect(x: 1, y: 12.5, width: 22, height: 8.5), cornerSize: CGSize(width: 2.5, height: 2.5))
            ctx.fill(racks, with: .foreground)
            ctx.blendMode = .destinationOut
            ctx.fill(Path(ellipseIn: CGRect(x: 4.5, y: 4.75, width: 3, height: 3)), with: .color(.black))
            ctx.fill(Path(ellipseIn: CGRect(x: 4.5, y: 15.25, width: 3, height: 3)), with: .color(.black))
        }
    }
}
