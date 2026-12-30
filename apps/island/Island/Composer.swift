import AppKit
import AVFoundation
import Observation

/// One line of the message being built, in the order it was said or typed,
/// or a file — a marked-up capture or a drop — riding the prompt as an attachment.
struct Row: Identifiable, Hashable {
    let id = UUID()
    var text: String
    let said: Bool
    var file: String? = nil
    /// A screenshot's place, held from the press so speech said meanwhile
    /// lands around it rather than ahead of it. Drawn as nothing.
    var pending = false
}

enum Target: Hashable {
    case session(SessionKey)
    case new
}

/// The panel's layout, the reader's pick and never switched for them: compact,
/// one row with the orb beside the input, or expanded, the orb alone in the
/// middle with input and send beneath it.
enum InputMode: String, CaseIterable {
    case compact, expanded

    var label: String { self == .expanded ? "Expanded" : "Compact" }
}

/// The new-session bar's dropdowns.
enum MenuID: Hashable { case model, project, machine, stance }

/// One attached project on one machine. A project as the reader thinks of it is
/// every checkout of one repository, as `projectGroups.ts` reads it.
struct Checkout: Identifiable, Hashable {
    let server: UUID
    var project: Project

    var id: String { "\(server) \(project.path)" }
    var group: String { project.remote ?? id }
}

/// A machine Dray's window is connected to, as the server's `island_links` answers.
struct IslandLink: Decodable {
    let id: String
    let name: String
    let url: String
    let token: String
}

/// The draft and everything the panel does with it.
@MainActor @Observable
final class Composer {
    static let width: CGFloat = 520
    /// Above the Dock the window reaches this far below the cards, or their
    /// shadows stop in a straight line at its edge.
    static let shadowRoom: CGFloat = 12

    let store: Store
    let server: UUID
    /// A bot's reply read aloud when its turn ends.
    let voice = Voice()
    let bubbles = Bubbles()
    /// Labs, off until turned on in Dray's Settings or the menu: a bot's finished reply drawn as a bubble, in place of the Done pill.
    var bubblesOn = UserDefaults.standard.string(forKey: "island.bubbles") == "on" {
        didSet {
            UserDefaults.standard.set(bubblesOn ? "on" : "off", forKey: "island.bubbles")
            if !bubblesOn { bubbles.clearAll() }
        }
    }
    /// Labs: a bot's reply read aloud when its turn ends. Speaks only once Settings has downloaded the model.
    var voiceOn = UserDefaults.standard.string(forKey: "island.voice") == "on" {
        didSet {
            UserDefaults.standard.set(voiceOn ? "on" : "off", forKey: "island.voice")
            if !voiceOn { voice.unload() }
        }
    }
    /// Its reply will be read aloud, which says it is done as the Done pill would.
    var speaks: Bool { voiceOn && Voice.installed }
    /// The corner's bubbles: how far down and across the screen they start, and how wide one may grow.
    var bubbleTop: CGFloat = 0
    var bubbleWidth: CGFloat = 400
    var bubbleLeft: CGFloat = 0

    /// Every event of every session: a bot's turn ending, however it was asked, is read
    /// aloud and drawn as a bubble, in place of the Done pill. Not while Dray is in front,
    /// where the reader already reads it, nor from a bot filed in another space, unless a
    /// held-⌃ send asked for it.
    func heard(_ key: SessionKey, _ e: AgentEvent) {
        let text = bubbles.finished(key, e)
        let asked = voice.heard(key, e)
        let toBot = answeredBot(key, e)
        // A reply that only named a video has nothing to show or say, so Done says it instead.
        guard let text, asked || !(Self.drayInFront || hushed(key)), !reportsToBot(key), !toBot, !ReplyMedia(text).isEmpty else { return }
        let bot = store.bot(key)
        // A bot's reply read aloud shows its bubble with its first sound, through `voice.started`.
        if let bot, speaks {
            voice.say(text, bot: bot, key: key, asked: asked)
            replied[key] = Date()
        } else if bubblesOn {
            bubbles.add(key, bot, title: store.items[key]?.title ?? "Task", text)
            replied[key] = Date()
        }
    }
    /// Its bot is filed in another space than the one Dray shows. Read afresh, since Dray
    /// writes it as either moves.
    private func hushed(_ key: SessionKey) -> Bool {
        guard let bot = store.bot(key) else { return false }
        let quiet = UserDefaults.standard.string(forKey: "island.quietBots") ?? ""
        return quiet.split(separator: " ").contains { $0 == bot.id }
    }
    /// Each session's events since its last turn ended, read whole once it ends.
    @ObservationIgnored private var turnSoFar: [SessionKey: [AgentEvent]] = [:]

    /// The turn `e` ends passed its reply back to a bot that asked with `--ask`: not said to
    /// the reader, so neither drawn nor read aloud, as the chat draws it (#2357). Kept for every
    /// session and the bot looked up at the end: an ask that opens a bot's chat lands before
    /// the island knows the session is one.
    private func answeredBot(_ key: SessionKey, _ e: AgentEvent) -> Bool {
        guard e.subagent == nil, !e.payload.isTransient else { return false }
        turnSoFar[key, default: []].append(e)
        guard case .turnCompleted = e.payload else { return false }
        let turn = turnSoFar.removeValue(forKey: key) ?? []
        return store.bot(key) != nil && !repliesToBots(botItems(turn)).isEmpty
    }

    /// When a turn's reply last became a bubble or a voice, so Dray's Done for that turn is not shown twice.
    @ObservationIgnored private var replied: [SessionKey: Date] = [:]

    /// A task a bot started, any session started by another, or a bot's routine run:
    /// what it says goes to whoever started it, never to the reader.
    func reportsToBot(_ key: SessionKey) -> Bool {
        guard let item = store.items[key] else { return false }
        return item.hidden == true || item.routineRun != nil || item.adoptedBy != nil
            || item.parentSessionId.map { $0 != item.sessionId } == true
    }

    /// The picked bot is reading its reply aloud, which the panel draws as it draws recording.
    var speaking: Bool { voice.state != .idle && !voice.paused && voice.key != nil && voice.key == key }
    /// A held-⌃ visit: listening, transcribing and sending draw on the face alone, never the panel.
    /// Cleared by the next open, so it holds through the close animation.
    var holding = false
    /// A held-⌃ send's turn is running: the face waits, small, for the reply.
    var awaiting: Bool { voice.waitingKey != nil && voice.waitingKey == key && !speaking && dictation == .idle }
    /// A card waiting on the reader, or a draft they are writing, is never hidden behind the face.
    var avatarOnly: Bool {
        guard ask == nil else { return false }
        return holding || ((speaking || awaiting) && typing.isEmpty && rows.isEmpty)
    }
    // A notice is about the last thing tried, so whatever the reader does next retires it.
    var rows: [Row] = [] { didSet { notice = nil } }
    var typing = "" { didSet { if typing != oldValue { notice = nil } } }
    var target: Target? { didSet { viewing = nil } }
    /// A transcript image drawn over the whole card, among the others it arrived with; X or Esc puts it away.
    var viewing: Viewing?

    struct Viewing: Equatable {
        var images: [ImageRef]
        var index: Int
        var current: ImageRef { images[index] }
    }

    /// ← and → through the images the open one arrived with, round the ends.
    func step(_ by: Int) {
        guard var v = viewing, v.images.count > 1 else { return }
        v.index = (v.index + by + v.images.count) % v.images.count
        viewing = v
    }
    var dictation = Dictation.idle {
        didSet {
            // Decided as the pill appears, so the hint arrives with it rather than a beat later.
            // A recording begun under Sent is new work: the draft comes back and the panel stays.
            if dictation == .starting { sent = false; notice = nil; drawHint = UserDefaults.standard.integer(forKey: "island.drawHints") < Self.drawHints }
            if !listening { drawHint = false }
            if (dictation == .recording) != (oldValue == .recording) {
                recordingSince = dictation == .recording ? Date() : nil
                recordingChanged(dictation == .recording)
                // Counted once the microphone is open, so a refused start spends nothing.
                if dictation == .recording, drawHint {
                    UserDefaults.standard.set(UserDefaults.standard.integer(forKey: "island.drawHints") + 1, forKey: "island.drawHints")
                }
            }
        }
    }
    var listening: Bool { dictation == .starting || dictation == .recording }
    /// Makes the panel key again. The drawing overlay lets clicks through while
    /// recording, so a click elsewhere takes the keys, and focus in a panel
    /// that is not key leaves ⏎ going to that other app.
    @ObservationIgnored var takeKeys: () -> Void = {}
    /// For the drawing overlay, up for exactly as long as the microphone records.
    @ObservationIgnored var recordingChanged: (Bool) -> Void = { _ in }
    /// When the microphone opened, for the timer; `nil` unless recording.
    var recordingSince: Date?
    var mode = InputMode(rawValue: UserDefaults.standard.string(forKey: "island.mode") ?? "") ?? .expanded {
        didSet { UserDefaults.standard.set(mode.rawValue, forKey: "island.mode") }
    }
    /// The session's newest turn over the input, or the input alone.
    /// A string, as Dray's Settings writes every island pick.
    var transcript = UserDefaults.standard.string(forKey: "island.transcript") != "hidden" {
        didSet { UserDefaults.standard.set(transcript ? "shown" : "hidden", forKey: "island.transcript") }
    }
    /// The pinch is taught in the title row until the reader has pinched this many times.
    static let pinchHints = 3
    var pinchHint = UserDefaults.standard.integer(forKey: "island.pinches") < Composer.pinchHints

    func pinched() {
        let n = UserDefaults.standard.integer(forKey: "island.pinches") + 1
        UserDefaults.standard.set(n, forKey: "island.pinches")
        pinchHint = n < Self.pinchHints
    }
    var level: Float = 0
    var notice: String? { didSet { retryPath = nil } }
    /// The recording a failed transcription kept, offered beside its notice.
    private(set) var retryPath: String?
    /// Speech a mid-recording cut could not transcribe, and the screenshot it
    /// belongs ahead of. Apart from `notice`, which the shot's own row retires:
    /// those words have already left the recording, so this is their only copy.
    private(set) var lostCut: (path: String, before: UUID)?
    var sending = false
    /// A ⌘S on its way; a second press meanwhile would save the same words twice.
    @ObservationIgnored private var saving = false
    /// A screenshot is in flight; Send waits for its row.
    var capturing = false
    /// "Hold Shift to draw", until the first stroke of a dictation, for a reader's first few dictations.
    var drawHint = false
    static let drawHints = 5
    /// A lost cut is being transcribed again; Send waits for its words.
    private(set) var retryingCut = false
    /// Bumped to put focus in the input: every open, and every new task.
    var opens = 0
    /// Drawn open; the window lags it on the way out, so the close can animate.
    var shown = false {
        didSet {
            if oldValue, !shown { released() } else if !oldValue, shown { leaving = nil; coverDone() }
            if shown != oldValue { Sound.keepAwake(shown) }
        }
    }
    /// The panel can be seen: open on a Space the reader left, or covered, it is not, and nothing on it animates.
    var onScreen = true
    /// Whether the panel has held the keys since it opened, which is when a bare Esc reaches it.
    var keyed = false
    var closeHint: String { keyed ? "Esc" : "⌘Esc" }
    var notchHeight: CGFloat = 0
    var placement = Placement(rawValue: UserDefaults.standard.string(forKey: "island.placement") ?? "") ?? .notch {
        didSet { UserDefaults.standard.set(placement.rawValue, forKey: "island.placement") }
    }

    /// Takes what Dray's Settings wrote. Assigned only where it moved, or the write-back would bump the menu for nothing.
    func reloadPrefs() {
        let d = UserDefaults.standard
        if let p = Placement(rawValue: d.string(forKey: "island.placement") ?? ""), p != placement { placement = p }
        if let m = InputMode(rawValue: d.string(forKey: "island.mode") ?? ""), m != mode { mode = m }
        let t = d.string(forKey: "island.transcript") != "hidden"
        if t != transcript { transcript = t }
        let b = d.string(forKey: "island.bubbles") == "on"
        if b != bubblesOn { bubblesOn = b }
        let v = d.string(forKey: "island.voice") == "on"
        if v != voiceOn { voiceOn = v }
    }

    // A new session's picks.
    var checkouts: [Checkout] = []
    /// Where a new task runs. A different machine answers a different agent and model list.
    var checkout: Checkout? {
        didSet { if checkout?.server != oldValue?.server { Task { await settlePicks() } } }
    }
    var projectPath: String? { checkout?.project.path }
    /// The machine a new task's agent and model lists are read from.
    var pickedServer: UUID { checkout?.server ?? server }
    private var agentsOn: [UUID: [AgentAvailability]] = [:]
    private var modelsOn: [UUID: [String: [Model]]] = [:]
    var agents: [AgentAvailability] { agentsOn[pickedServer] ?? [] }
    var models: [String: [Model]] { modelsOn[pickedServer] ?? [:] }
    var harness = UserDefaults.standard.string(forKey: "island.harness") ?? "claude_code" {
        didSet { UserDefaults.standard.set(harness, forKey: "island.harness") }
    }
    var modelPicks = Prefs.map("models")
    var effortPicks = Prefs.map("efforts")
    var stance = UserDefaults.standard.string(forKey: "island.stance") ?? "auto" {
        didSet { UserDefaults.standard.set(stance, forKey: "island.stance") }
    }
    /// The reader's worktree pick per project; a project never toggled takes one.
    private var worktreeByProject = UserDefaults.standard.dictionary(forKey: "island.worktreeByProject") as? [String: Bool] ?? [:]
    var worktree: Bool {
        get { projectPath.flatMap { worktreeByProject[$0] } ?? true }
        set {
            guard let projectPath else { return }
            worktreeByProject[projectPath] = newValue
            UserDefaults.standard.set(worktreeByProject, forKey: "island.worktreeByProject")
        }
    }
    var openMenu: MenuID?
    /// The view's focus, mirrored for the key monitor: `nil` is a row's or a card's
    /// own text box, or no field at all, where ↑/↓ are not the list's.
    var field: Field?

    // The session list.
    /// Hidden until asked for — the title, ⌘F or ↑/↓ — and again once the
    /// reader picks, types or talks.
    var listShown = false
    var search = ""
    /// Bumped by ⌘F, so the view can focus the search field.
    var searches = 0

    /// Set for the moment between a send landing and the panel closing, which says it went.
    private(set) var sent = false
    /// What that moment says: Sent, Saved as draft, or what a card's answer did.
    private(set) var sentLabel = "Sent"
    /// Cards answered since the panel opened, so the last one can speak for the lot.
    @ObservationIgnored private var answered = 0
    /// Panel opens, so a refusal landing after a reopen leaves the new count alone.
    @ObservationIgnored private var visit = 0
    /// Return and number keys on a questions card, whose answers live in its view.
    var submits = 0
    var digits = 0
    private(set) var digit = 0
    /// The session whose card is up, picked from the list; the oldest when unpicked.
    var askTab: SessionKey?
    /// The waiting sessions drawn as a list in place of the card, opened from its title.
    var asksListed = false
    /// The list is on screen, covering the card: a list of one is never drawn.
    var listing: Bool { asksListed && attention.count > 1 }
    /// Every ask's id in the order it arrived, which is the order the tabs are in.
    private var askOrder: [String] = []
    /// Asks the reader put away: still waiting in Dray, out of the pill and the cards until a new ask comes.
    private var dismissed: Set<String> = []

    @ObservationIgnored var hide: () -> Void = {}
    @ObservationIgnored var present: () -> Void = {}
    @ObservationIgnored var pillChanged: () -> Void = {}
    @ObservationIgnored var reposition: () -> Void = {}
    @ObservationIgnored private var asksPending = false
    /// Hides the panel, runs the screenshot overlay, and opens it again.
    @ObservationIgnored var capture: () -> Void = {}
    @ObservationIgnored private var lastUsed = UserDefaults.standard.string(forKey: "island.lastSession")
    /// `servers.json` ids here, since the store names a server by UUID.
    @ObservationIgnored private var machineIds: [String: UUID] = [:]

    init(store: Store, server: UUID) {
        self.store = store
        self.server = server
        store.asksChanged = { [weak self] in self?.asksChanged() }
        store.linksMayHaveMoved = { [weak self] in Task { await self?.followApp() } }
        store.boatChanged = { [weak self] in
            guard let self else { return }
            // `self.store`, not the init's argument: the store owns this closure, so capturing it is a cycle.
            dismissedBoats.formIntersection(self.store.boatAlerts)
            // A sandbox newly warning is news: the pill lights up once, as an ask's does, then rests.
            let warning = Set(self.store.boatAlerts.map(\.server))
            if let refusal, !warning.contains(refusal.server) { self.refusal = nil }
            if !warning.subtracting(boatsWarned).isEmpty, !shown { announce() }
            boatsWarned = warning
            pillChanged()
        }
    }

    // MARK: Cards and alerts

    /// A session's asks the island still offers, oldest first.
    private func waiting(_ key: SessionKey) -> [AgentEvent] {
        (store.asks[key] ?? []).filter { $0.payload.askId.map { !dismissed.contains($0) } ?? true }
    }

    /// The sessions waiting on the reader, oldest ask first: the tabs over the card.
    var attention: [SessionKey] {
        func first(_ asks: [AgentEvent]) -> Int {
            asks.compactMap { $0.payload.askId.flatMap(askOrder.firstIndex) }.min() ?? .max
        }
        // The answered card is gone to the reader already, so no pill waits on it.
        return store.asks.filter { waiting($0.key).contains { $0.id != leaving?.event.id } }
            .sorted { (first($0.value), $0.key.id) < (first($1.value), $1.key.id) }
            .map(\.key)
    }

    /// The card the panel draws in place of the draft: the picked tab's oldest
    /// ask, so answering one moves to the next. Held back while the reader is
    /// busy in the panel, unless they came for the cards.
    var ask: (key: SessionKey, event: AgentEvent)? {
        if !shown, let leaving { return leaving }
        guard cardsFirst || !busy else { return nil }
        let keys = attention
        guard let key = askTab.flatMap({ keys.contains($0) ? $0 : nil }) ?? keys.first,
              let event = waiting(key).first else { return nil }
        return (key, event)
    }

    /// Something under way in the panel that news must not interrupt: words
    /// being said, a draft not yet sent, the list or a menu open.
    var busy: Bool { dictation != .idle || !rows.isEmpty || !typing.isEmpty || listShown || openMenu != nil }
    /// Set by the attention pill, whose whole point is the cards.
    @ObservationIgnored var cardsFirst = false
    /// The last card, answered: drawn while the panel closes, since the
    /// answer's reply lands mid-close and the draft flashed in its place.
    private var leaving: (key: SessionKey, event: AgentEvent)?
    /// News that landed while the reader was busy in the panel, so nothing
    /// sounded; it sounds once, when it can first be seen.
    @ObservationIgnored private var heldAsk = false
    @ObservationIgnored private var heldDone = false

    /// A reconnect empties and refills the asks one session at a time, so the
    /// change is read once the burst has landed, not at every step of it.
    /// Nothing opens on its own: a new ask chimes and the pill says how many wait.
    private func asksChanged() {
        guard !asksPending else { return }
        asksPending = true
        DispatchQueue.main.async { [self] in
            asksPending = false
            let ids = store.asks.values.flatMap { $0.compactMap(\.payload.askId) }
            let fresh = ids.filter { !askOrder.contains($0) }
            let hadCards = askOrder.contains { !dismissed.contains($0) }
            askOrder = askOrder.filter(ids.contains) + fresh
            // Answered elsewhere down to one: the list is gone, so it must not reopen when another lands.
            if attention.count < 2 { asksListed = false }
            // A new ask brings back every one put away: dismissing quiets the pill, it answers nothing.
            if fresh.isEmpty { dismissed.formIntersection(ids) } else { dismissed = [] }
            // A dismissed ask answered in Dray is no card leaving, so it closes nothing here.
            let live = ids.filter { !dismissed.contains($0) }
            if !fresh.isEmpty {
                // An idle open panel draws the card at once, which says enough.
                if !shown { announce() } else if busy || sent { heldAsk = true }
                coverDone()
                // Any still unseen waits, its clock stopped until it is.
                doneClock += 1
            }
            // The last card answered is the panel's job done.
            // Not while the reader is busy: a card answered elsewhere leaves them their draft.
            // Nor under a card's flash, which closes the panel itself once read,
            // nor on a new session, which the reader asked for with ⌘N.
            if live.isEmpty, hadCards, shown, !busy, !sent, target != .new { hide() }
            // Answered elsewhere with the panel shut: the done pill is back in view, its clock with it.
            if live.isEmpty, hadCards, !shown {
                unseenDone = []
                if !done.isEmpty { startDoneClock() }
            }
            pillChanged()
        }
    }

    /// The pill's edge lit for news, for a moment: kept here rather than in
    /// the pill, which is drawn afresh on every close and lit again with it.
    var glowing = false
    @ObservationIgnored private var glowClock = 0

    /// News reaching a shut panel: the sound and the glow, once.
    func announce(sound: Bool = true) {
        if sound { chime() }
        glowClock += 1
        let clock = glowClock
        glowing = true
        Task {
            try? await Task.sleep(for: .seconds(2))
            guard clock == glowClock else { return }
            glowing = false
        }
    }

    /// Dray in front sounds its own notice, so a chime here would double it.
    private func chime() {
        if !Self.drayInFront { Sound.done?.playInBackground() }
    }

    /// The panel shut: what was held is shown now, as the pill, with its one sound.
    private func released() {
        viewing = nil
        cardsFirst = false
        asksListed = false
        let ask = heldAsk && !attention.isEmpty, finished = heldDone && !done.isEmpty
        heldAsk = false
        heldDone = false
        if ask || finished { announce() }
        if attention.isEmpty { unseenDone = [] }
        // Expiry waits while the panel is open, so any pill left gets its clock back here.
        if !done.isEmpty { startDoneClock() }
    }

    /// A held card came into view once the reader was free: its sound now.
    func cardShown() {
        guard heldAsk, shown else { return }
        heldAsk = false
        chime()
    }

    /// One session's asks put away, or every session's with none named; the
    /// pill goes once nothing is left. Nothing is answered, and the next new
    /// ask brings every one back with it.
    func dismissAsks(_ key: SessionKey? = nil) {
        let asks = key.map { [store.asks[$0] ?? []] } ?? Array(store.asks.values)
        dismissed.formUnion(asks.flatMap { $0.compactMap(\.payload.askId) })
        if askTab == key || key == nil { askTab = nil }
        asksListed = false
        if attention.isEmpty, !busy { hide() }
        pillChanged()
    }

    /// The attention pill: the panel, on the cards, whatever the draft holds.
    func openCards() {
        cardsFirst = true
        present()
    }

    /// A dev build shares the release identifier, so this answers for both.
    static var drayInFront: Bool { NSWorkspace.shared.frontmostApplication?.bundleIdentifier == "com.yogesh.dray" }

    var isQuestions: Bool { if case .questionsAsked = ask?.event.payload { true } else { false } }

    /// Sessions that finished while Dray was out of sight, newest last: the
    /// done pill, in place of Dray's banner, until its clock runs out.
    var done: [SessionKey] = [] {
        didSet {
            notes = notes.filter { done.contains($0.key) }
            waiting = waiting.filter { done.contains($0.key) }
            // A pill emptied under the pointer, by a merge or a click, never hears it leave.
            if done.isEmpty, doneHovered { doneHovered = false }
            pillChanged()
        }
    }
    /// What a session in `done` says in place of "Done": a bot's "2 tasks waiting on you".
    var notes: [SessionKey: String] = [:]
    /// The tasks behind a bot's note, its card's rows, which the pill grows into under the pointer.
    var waiting: [SessionKey: [WaitingTask]] = [:]
    /// Held while the pointer is on the pill, so it never goes from under a click.
    var doneHovered = false { didSet { if !doneHovered { startDoneClock() } } }
    @ObservationIgnored private var doneClock = 0
    /// Finished while the panel or the attention pill covered the done pill,
    /// so never seen; only these come back once it is uncovered.
    @ObservationIgnored private var unseenDone: Set<SessionKey> = []
    static let doneFor: Duration = .seconds(6)

    /// Something to draw while the panel is shut: a card waiting outranks news.
    var hasPill: Bool { !attention.isEmpty || !done.isEmpty || !boatAlerts.isEmpty }

    /// Standing until extended, stopped or dismissed.
    var boatAlerts: [BoatAlert] { store.boatAlerts.filter { !dismissedBoats.contains($0) } }
    /// Keyed on the whole alert, `stopsAt` included, so a later warning about
    /// the same sandbox is news again.
    private var dismissedBoats: Set<BoatAlert> = []
    /// Sandboxes already warning, so an alert redrawn with a new stop time is not announced again.
    @ObservationIgnored private var boatsWarned: Set<String> = []

    func dismissBoat(_ alert: BoatAlert) {
        dismissedBoats.insert(alert)
        if refusal?.server == alert.server { refusal = nil }
        pillChanged()
    }
    /// Why the last Extend didn't take: a trial's cap, Dray being closed. Kept with the sandbox it was said of, so it
    /// is drawn under that one's warning alone and goes when the warning does.
    private var refusal: (server: String, why: String)?
    var boatRefused: String? {
        guard let refusal, boatAlerts.first?.server == refusal.server else { return nil }
        return refusal.why
    }

    /// Sets the time left. It does not add, and it is every later resume's length too.
    func extendBoat(_ alert: BoatAlert, minutes: Int) async {
        let args: [String: JSON] = ["id": .string(alert.server), "minutes": .number(Double(minutes))]
        do {
            let _: JSON = try await store.call(server, "extend_boat", args, as: JSON.self)
            refusal = nil
        } catch {
            refusal = (alert.server, error.localizedDescription)
        }
    }

    /// Dray says a session finished, or with `note` what it waits on, where its banner would have.
    func finished(_ id: String, note: String? = nil, rows: [WaitingTask]? = nil, waited: Bool = false) {
        guard let key = store.items.keys.first(where: { $0.id == id }) else {
            // Dray reports a remote session over its own socket, which can be ahead
            // of this island's read of that machine. A pill keyed to a guess opens
            // nothing, so it waits for the index a while and is dropped after.
            Task {
                for _ in 0..<20 {
                    try? await Task.sleep(for: .milliseconds(500))
                    if store.items.keys.contains(where: { $0.id == id }) { return finished(id, note: note, rows: rows) }
                }
            }
            return
        }
        // One meant for a bot is nothing here.
        if note == nil, reportsToBot(key) { return }
        // A reply is its own bubble, or a bot's read aloud. Dray's word and the turn's own
        // event race, so Done waits a little for the bubble and shows where none came:
        // a turn with no words, a failed one, or one the live feed missed.
        if note == nil, !waited, bubblesOn || (speaks && store.bot(key) != nil) {
            Task {
                for _ in 0..<10 {
                    // Taken, so a later turn with no words of its own still gets its Done.
                    if let at = replied.removeValue(forKey: key), Date().timeIntervalSince(at) < 15 { return }
                    try? await Task.sleep(for: .milliseconds(300))
                }
                finished(id, note: note, rows: rows, waited: true)
            }
            return
        }
        // A bot's turn ending beside its waiting notice must not turn the notice into "Done".
        let kept = note ?? notes[key]
        let keptRows = rows ?? waiting[key]
        // One assignment: removed and appended apart, `done` read empty between and let go of the hover.
        done = done.filter { $0 != key } + [key]
        notes[key] = kept
        waiting[key] = keptRows
        if shown || !attention.isEmpty { unseenDone.insert(key) } else { unseenDone.remove(key) }
        // Its pill only hangs while the panel is shut, so its clock starts then,
        // and one already running must not clear this with what it was timing.
        if shown {
            heldDone = true
            doneClock += 1
        } else {
            announce()
            startDoneClock()
        }
    }

    /// The panel or the attention pill now covers the done pill: what it
    /// already showed is spent, not brought back when it is uncovered.
    private func coverDone() {
        if done.contains(where: { !unseenDone.contains($0) }) { done.removeAll { !unseenDone.contains($0) } }
    }

    private func startDoneClock() {
        doneClock += 1
        let clock = doneClock
        Task {
            try? await Task.sleep(for: Self.doneFor)
            // Only a pill on screen runs out; one under the panel or the attention pill waits.
            if clock == doneClock, !doneHovered, !shown, attention.isEmpty { done = [] }
        }
    }

    /// A finished session's title clicked: the island opens on it, and the news is spent.
    func openDone(_ key: SessionKey) {
        done = []
        pick(.session(key))
        present()
    }

    /// The done pill's Open in app: Dray comes forward, and its sidebar already marks the rest unread.
    func openDoneInApp(_ key: SessionKey) {
        done = []
        Task { await showInApp(key) }
    }

    /// A waiting task's card clicked: Dray comes forward on the task, as the bot chat card's ⌘-click.
    func openWaiting(_ chat: SessionKey, _ task: WaitingTask) {
        openDoneInApp(taskKey(chat, task.id))
    }

    /// Lands a waiting task's PR the bot chat card's way (`Store.mergeTask`), then the task
    /// settles. Answers why it failed, or nil once landed and its card gone.
    func mergeWaiting(_ chat: SessionKey, _ task: WaitingTask, method: String) async -> String? {
        guard let pr = task.pr else { return nil }
        let key = taskKey(chat, task.id)
        // The app names a remote task's repo `dray://<machine>/<path>`; its own server wants the path.
        let cwd = store.items[key]?.projectPath ?? task.projectPath.replacing(/^dray:\/\/[^\/]+/, with: "")
        store.lastError = nil
        guard await store.mergeTask(key.server, taskId: task.id, cwd: cwd, number: pr.number,
                                    branch: pr.headRefName, method: method)
        else { return store.lastError ?? "Couldn't merge." }
        waiting[chat]?.removeAll { $0.id == task.id }
        if waiting[chat]?.isEmpty == true { done.removeAll { $0 == chat } }
        return nil
    }

    /// Where a task lives: a copy on a connected server, since a machine paired directly
    /// and shared too lists it twice; the bot chat's server where this island holds none.
    private func taskKey(_ chat: SessionKey, _ id: String) -> SessionKey {
        store.items.keys.first { $0.id == id && store.serverState[$0.server] == .connected } ?? SessionKey(server: chat.server, id: id)
    }

    /// The pill drawn while the panel is shut is the done pill, which ⌘⏎ answers. A boat warning is drawn ahead of
    /// it, and Esc and ⌘⏎ were held system-wide then for a pill that was not on screen.
    var donePillUp: Bool { !shown && attention.isEmpty && boatAlerts.isEmpty && !done.isEmpty }

    /// A number key on a card: a permission's option outright, a question's toggled.
    func pickOption(_ i: Int) {
        // The flash, the list or a recording covers the card, so a key now would answer one the reader cannot see.
        guard !sent, !listing, !listening else { return }
        switch ask?.event.payload {
        case .permissionRequested(let r)? where r.options.indices.contains(i):
            Task { await respond(r.options[i].id) }
        case .questionsAsked?:
            digit = i
            digits += 1
        default:
            break
        }
    }

    /// Open in app on the done pill, ⌘⏎ under it, or ⌘-click on the title: Dray's window, on this session. A closed app is
    /// launched and asked again once its window can answer.
    func showInApp(_ key: SessionKey) async {
        let args: [String: JSON] = ["sessionId": .string(key.id)]
        for attempt in 0..<16 {
            if (try? await store.call(server, "show_session", args, as: JSON.self)) != nil {
                hide()
                return
            }
            if attempt == 0 {
                // Bundled, the island sits at Dray.app/Contents/Helpers; in a dev build there is no Dray around it.
                let host = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
                let app = host.pathExtension == "app" ? host : NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.yogesh.dray")
                if let app { _ = try? await NSWorkspace.shared.openApplication(at: app, configuration: NSWorkspace.OpenConfiguration()) }
            }
            try? await Task.sleep(for: .seconds(1))
        }
        notice = "Couldn't open Dray."
    }

    func respond(_ optionId: String) async {
        guard let (key, e) = ask, case .permissionRequested(let r) = e.payload else { return }
        let option = r.options.first { $0.id == optionId }
        let label = switch option?.kind {
        case "once"?: "Allowed once"
        case "always_rule"?, "always_directory"?, "switch_mode"?: "Always allowed"
        case "deny"?: "Denied"
        default: option?.behavior == "deny" ? "Denied" : "Allowed once"
        }
        let counted = visit
        closeOnLastCard(key, e, label)
        await store.respond(key, requestId: r.requestId, optionId: optionId)
        keepIfRefused(key, e, counted)
    }

    func answer(_ answers: [String: String]) async {
        guard let (key, e) = ask, case .questionsAsked(let r) = e.payload else { return }
        let counted = visit
        closeOnLastCard(key, e, "Sent")
        await store.answer(key, requestId: r.requestId, answers: answers)
        keepIfRefused(key, e, counted)
    }

    /// The last card answered says what was done, then the panel closes, all
    /// before the reply removes it, which drew the draft for a moment first.
    /// Several answered in one visit are told as a group.
    private func closeOnLastCard(_ key: SessionKey, _ e: AgentEvent, _ label: String) {
        answered += 1
        guard !busy, attention == [key], waiting(key).count == 1 else { return }
        leaving = (key, e)
        Sound.send?.playInBackground()
        flash(answered > 1 ? "\(answered) answered" : label)
    }

    /// An answer that did not land leaves the card waiting: back on screen, or its pill back.
    private func keepIfRefused(_ key: SessionKey, _ e: AgentEvent, _ counted: Int) {
        guard store.asks[key]?.contains(where: { $0.id == e.id }) == true else { return }
        // Uncounted, or answering it again on retry reads as two cards answered.
        if visit == counted { answered = max(answered - 1, 0) }
        guard leaving?.event.id == e.id else { return }
        leaving = nil
        sent = false
        pillChanged()
    }

    var key: SessionKey? {
        if case .session(let k) = target { return k }
        return nil
    }

    /// Each file stands in the text where it sits in the draft — `[Image 1]`,
    /// or a file's name — so the model can tell which words are about which
    /// image when they arrive as blocks of their own.
    var prompt: String {
        (rows.map { $0.file == nil ? $0.text : "[\(label($0))]" } + [typing])
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
    }

    /// An image numbered by its place among the draft's images, the order its
    /// block reaches the model in; any other file by its name, which the model
    /// sees as a path.
    func label(_ row: Row) -> String {
        guard let file = row.file else { return "" }
        guard Self.isImage(file) else { return URL(fileURLWithPath: file).lastPathComponent }
        // By row, not by path: one image dropped twice is two blocks on the wire.
        let before = rows.prefix { $0.id != row.id }.filter { $0.file.map(Self.isImage) == true }
        return "Image \(before.count + 1)"
    }

    /// Holds the next screenshot's place at the end of the draft.
    func reserveShot() -> UUID {
        let row = Row(text: "", said: false, pending: true)
        rows.append(row)
        return row.id
    }

    /// Puts the shot in its held place, or gives the place up for a cancel.
    func fillShot(_ id: UUID, _ path: String?) {
        guard let i = rows.firstIndex(where: { $0.id == id }) else { return }
        if let path {
            rows[i].file = path
            rows[i].pending = false
        } else {
            rows.remove(at: i)
        }
    }

    /// What Dray sends as pixels (`attachments.rs`): these types, up to 5MB.
    /// Anything else rides as a path the model opens itself.
    static func isImage(_ path: String) -> Bool {
        ["png", "jpg", "jpeg", "gif", "webp"].contains(URL(fileURLWithPath: path).pathExtension.lowercased())
            && ((try? FileManager.default.attributesOfItem(atPath: path)[.size] as? Int) ?? .max) <= 5 * 1024 * 1024
    }

    /// Paths for `send_msg`, which reads each and sends an image as pixels, anything else as a path.
    var attachments: [String] { rows.compactMap(\.file) }

    /// An image alone is a message, as it is in Dray's own composer.
    var canSend: Bool { !capturing && !retryingCut && !rows.contains(where: \.pending) && (!prompt.isEmpty || !attachments.isEmpty) }

    var modelId: String {
        Picks.usableModel(models[harness] ?? [], modelPicks[harness] ?? Picks.defaultModel[harness] ?? "", harness)
    }

    var model: Model? { models[harness]?.first { $0.id == modelId } }
    var effort: String? { model.flatMap { Picks.usableEffort($0, effortPicks[modelId]) } }

    /// Newest first, narrowed by the search, set-aside sessions left out by the
    /// sidebar's rule: flagged, or untouched for three days.
    /// ponytail: the sidebar keeps a stale parent while a child still moves; this does not.
    var listed: [(key: SessionKey, item: SessionItem)] {
        let q = search.trimmingCharacters(in: .whitespaces).lowercased()
        // `modified` is RFC3339 UTC with milliseconds, so it orders as a string.
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let stale = formatter.string(from: Date().addingTimeInterval(-3 * 24 * 3600))
        return store.items
            .filter { _, item in item.hidden != true && item.archived != true && item.aside != true && item.modified > stale }
            .map { (key: $0.key, item: $0.value) }
            .filter { s in
                // A bot's row shows its name, not the session's title or folder.
                if let bot = store.bot(s.key) { return q.isEmpty || bot.name.lowercased().contains(q) }
                return q.isEmpty || s.item.title.lowercased().contains(q) || s.item.project.lowercased().contains(q)
            }
            .sorted { $0.item.modified > $1.item.modified }
    }

    // MARK: Opening

    /// The session Dray's window has open, taken as the pick. Silent on any
    /// failure — no app, the new-task page, a machine not loaded yet — which leaves the pick as it was.
    func adoptAppSelection() async {
        guard case .string(let id)? = try? await store.call(server, "selected_session", as: JSON.self, timeout: .milliseconds(500))
        else { return }
        // By id alone, which is unique across machines.
        if let k = store.items.keys.first(where: { $0.id == id }) { pick(.session(k)) }
    }

    /// A project path as Dray keys it: as is on This Mac, `dray://<machine>/…`
    /// on another. Drafts are Dray's own list on This Mac, so a remote one is
    /// saved there under this spelling, as the app saves its own.
    private func qualified(_ path: String, on: UUID) -> String {
        guard on != server, let machine = machineIds.first(where: { $0.value == on })?.key else { return path }
        return "dray://\(machine)\(path)"
    }

    /// Takes the machines Dray's window is connected to as this island's own. The
    /// island is its companion, so it holds no list and opens no login of its own.
    /// Left as it is when This Mac's server cannot answer, since that says nothing about them.
    func followApp() async {
        guard store.serverState[server] == .connected,
              let links: [IslandLink] = try? await store.call(server, "island_links") else { return }
        store.follow(links.map { link in
            let id = machineIds[link.id] ?? UUID()
            machineIds[link.id] = id
            return (Server(id: id, name: link.name, url: link.url), link.url, link.token)
        })
        if target == .new { await loadPicks() }
    }

    /// With nothing picked, the last session picked, else the newest.
    func opened() {
        // Cleared here rather than at the close, which would flash the draft back mid-shrink.
        sent = false
        holding = false
        answered = 0
        visit += 1
        keyed = true
        opens += 1
        notice = nil
        listShown = false
        if target == nil || key.map({ store.items[$0] == nil }) == true {
            target = listed.first { $0.key.id == lastUsed }.map { .session($0.key) }
                ?? listed.first.map { .session($0.key) }
                ?? .new
        }
        if target == .new { Task { await loadPicks() } }
        // Counted by the server off this connection; nothing is sent but the name.
        Task { _ = try? await store.call(server, "island_opened", as: JSON.self) }
    }

    func pick(_ t: Target) {
        target = t
        openMenu = nil
        switch t {
        case .new:
            listShown = false
            // A new visit to the draft, so an answer's flash must not cover it.
            sent = false
            opens += 1
            Task { await loadPicks() }
        case .session(let k):
            lastUsed = k.id
            UserDefaults.standard.set(k.id, forKey: "island.lastSession")
        }
    }

    var arrowsMoveList: Bool {
        ask == nil && openMenu == nil && field != nil && (listShown || typing.isEmpty)
    }

    /// ↑/↓ through the list; from a new session, ↓ lands on the first row.
    func move(_ delta: Int) {
        let opening = !listShown
        listShown = true
        let list = listed
        guard !list.isEmpty else { return }
        // Opening the list, either arrow lands on its top row, wherever the panel was.
        let at = opening ? nil : key.flatMap { k in list.firstIndex { $0.key == k } }
        let next = at.map { min(max($0 + delta, 0), list.count - 1) } ?? 0
        pick(.session(list[next].key))
    }

    /// Return in the list: the highlighted row, else the search's best match, then back to the input.
    func choose() {
        let list = listed
        if let first = list.first, !list.contains(where: { $0.key == key }) { pick(.session(first.key)) }
        listShown = false
        opens += 1
    }

    func escape() {
        if viewing != nil {
            viewing = nil
            return
        }
        if openMenu != nil {
            openMenu = nil
            return
        }
        if listShown {
            listShown = false
            return
        }
        // Mid-sentence Esc does nothing (the key monitor's rule), so a recording never ends here.
        hide()
    }

    /// Throws away what is being said: ⌘Esc, or quitting. A start still in
    /// flight sees `.idle` on landing and cancels itself, since this cancel may
    /// reach the server first.
    func cancelDictation() async {
        dictation = .idle
        _ = try? await store.call(server, "cancel_transcription", as: JSON.self)
    }

    // MARK: New session

    /// Read on every new task: projects get attached in Dray. One row per
    /// repository across every connected machine, This Mac's first. A machine
    /// that fails to answer just has no rows; only This Mac failing is worth saying.
    func loadPicks() async {
        let up = store.servers.filter { store.serverState[$0.id] == .connected }.map(\.id)
        var read: [UUID: [Project]] = [:]
        var failure: Error?
        let home = server
        await withTaskGroup(of: (UUID, Result<([Project], [AgentAvailability]), Error>).self) { group in
            for id in up {
                group.addTask { @MainActor [store] in
                    do {
                        // A stalled remote must not hold This Mac's projects for the default minute.
                        let wait: Duration = id == home ? .seconds(60) : .seconds(5)
                        async let p: [Project] = store.call(id, "list_projects", timeout: wait)
                        async let a: [AgentAvailability] = store.call(id, "agent_availability", timeout: wait)
                        return (id, .success(try await (p, a)))
                    } catch {
                        return (id, .failure(error))
                    }
                }
            }
            for await (id, answer) in group {
                switch answer {
                case .success(let (projects, agents)):
                    read[id] = projects
                    agentsOn[id] = agents
                case .failure(let error):
                    if id == server { failure = error }
                }
            }
        }
        if let failure { notice = failure.localizedDescription }
        checkouts = up.flatMap { id in (read[id] ?? []).map { Checkout(server: id, project: $0) } }
        if let held = checkouts.first(where: { $0.id == checkout?.id }) {
            checkout = held
        } else {
            checkout = lastUsedCheckout(checkouts)
        }
        await settlePicks()
    }

    /// The bar's picks made good on the picked machine, whose agents and models are its own.
    private func settlePicks() async {
        // The track draws the first installed agent for a missing pick, so send that one too.
        if let first = agents.first(where: \.available), !agents.contains(where: { $0.harness == harness && $0.available }) {
            harness = first.harness
        }
        await loadModels()
    }

    private func lastUsedCheckout(_ list: [Checkout]) -> Checkout? {
        list.max { $0.project.lastSelected < $1.project.lastSelected }
    }

    /// One row per project, each where its first checkout sits, so the reader's order holds.
    var projectGroups: [[Checkout]] {
        var order: [String] = []
        var groups: [String: [Checkout]] = [:]
        for c in checkouts {
            if groups[c.group] == nil { order.append(c.group) }
            groups[c.group, default: []].append(c)
        }
        return order.compactMap { groups[$0] }
    }

    /// Every checkout of the picked project: what the machine control chooses between.
    var siblings: [Checkout] { checkouts.filter { $0.group == checkout?.group } }

    /// Picking a project lands on the machine it last ran on.
    func pickProject(_ group: [Checkout]) {
        if let c = lastUsedCheckout(group) { pickCheckout(c) }
    }

    /// Stamped on the server as Dray's own pick is, or the next read would land back
    /// on the machine this moved away from.
    func pickCheckout(_ c: Checkout) {
        let now = Self.stamp.string(from: Date())
        if let i = checkouts.firstIndex(where: { $0.id == c.id }) { checkouts[i].project.lastSelected = now }
        checkout = checkouts.first { $0.id == c.id } ?? c
        Task { _ = try? await store.call(c.server, "set_last_selected_project", ["path": .string(c.project.path)], as: JSON.self) }
    }

    /// A checkout as the machine control names it: `MachineSelector`'s reading.
    /// Its machine, its folder where that machine holds two, and the folder alone
    /// where every one is on This Mac, which is otherwise never named.
    func checkoutLabel(_ c: Checkout, fullPath: Bool) -> String {
        let path = c.project.path
        let folder = fullPath ? path : (path as NSString).lastPathComponent
        let on = siblings.filter { $0.server == c.server }
        if on.count == siblings.count, c.server == server { return folder }
        return on.count > 1 ? "\(store.name(of: c.server)) · \(folder)" : store.name(of: c.server)
    }

    /// Whether the bar draws the machine control: a project only on This Mac says nothing.
    var showsMachine: Bool { siblings.count > 1 || checkout.map { $0.server != server } == true }

    func loadModels() async {
        let h = harness, on = pickedServer
        guard modelsOn[on]?[h] == nil else { return }
        // A failure caches nothing, or a read made before the socket was up
        // would leave the picker empty for the life of the process.
        do {
            let list: [Model] = try await store.call(on, "list_models", ["harness": .string(h)])
            modelsOn[on, default: [:]][h] = list
        } catch {
            notice = error.localizedDescription
        }
    }

    func pickModel(_ id: String) {
        modelPicks[harness] = id
        Prefs.set(modelPicks, "models")
    }

    /// The desktop's shortlist before the reader stars anything: every row not
    /// marked secondary, and the current pick whatever it is.
    var shortlist: [Model] {
        (models[harness] ?? []).filter { !($0.secondary ?? false) || $0.id == modelId }
    }

    /// The desktop composer's chords on the new-session bar: ⌘⇧A, ⇧Tab, ⌘⇧E and ⌘⇧P
    /// step agent, model, effort and project the way the app's do; ⌘⇧T is the worktree switch.
    func nextAgent() { harness = after(agents.filter(\.available).map(\.harness), harness) ?? harness }
    func nextModel() { if let id = after(shortlist.map(\.id), modelId) { pickModel(id) } }
    func nextEffort() {
        if let m = model, let level = after(m.efforts, effort) { pickEffort(level, for: m.id) }
    }
    func nextProject() {
        let groups = projectGroups
        guard let at = after(groups.map { $0[0].group }, checkout?.group),
              let next = groups.first(where: { $0[0].group == at }) else { return }
        pickProject(next)
    }

    private func after<T: Equatable>(_ list: [T], _ current: T?) -> T? {
        guard !list.isEmpty else { return nil }
        let i = current.flatMap { list.firstIndex(of: $0) } ?? -1
        return list[(i + 1) % list.count]
    }

    func pickEffort(_ level: String, for model: String) {
        effortPicks[model] = level
        Prefs.set(effortPicks, "efforts")
    }

    // MARK: Sending

    @discardableResult
    /// `flashing` false sends with no Sent and leaves the panel to the caller: a held-⌃ send.
    func send(flashing: Bool = true) async -> Bool {
        // The words still being spoken belong to this message, so a failed
        // transcription keeps the draft open, its notice and Retry with it.
        if dictation == .recording, !(await stopDictation()) { return false }
        // Closing the microphone takes the drawing still on screen; its image lands a moment later.
        // ponytail: polls for up to 30s; an awaitable per held row if this ever needs to be exact.
        var waited = 0
        while rows.contains(where: \.pending), waited < 300 {
            try? await Task.sleep(for: .milliseconds(100))
            waited += 1
        }
        // After the wait: a dictation started meanwhile holds words this send would leave behind.
        guard dictation == .idle else { return false }
        let text = prompt, files = attachments
        guard canSend, !sending, !saving, let target else { return false }
        if target == .new, projectPath == nil {
            notice = "Pick a project first."
            return false
        }
        sending = true
        defer { sending = false }
        // Sent is said here and the request runs behind it: the server answers
        // only after a session read and a git snapshot, ~200ms the reader would
        // otherwise watch. The message leaves the draft whole first, so nothing
        // typed after Return can join it.
        let sentRows = rows, sentTyping = typing
        rows = []
        typing = ""
        // A done held for this session is the turn this message follows on from,
        // and drawn as the panel closes it reads as an answer to the send.
        if case .session(let k) = target { done.removeAll { $0 == k } }
        Sound.send?.playInBackground()
        if flashing { flash("Sent") }
        let sent: SessionKey?
        var failure: String?
        switch target {
        case .session(let k):
            do {
                let landed = try await landed(files, on: k.server)
                sent = await store.send(k, text, attachments: landed)
                if sent == nil { failure = store.lastError }
            } catch {
                sent = nil
                failure = error.localizedDescription
            }
        case .new:
            sent = await create(text, files)
            if sent == nil { failure = notice }
        }
        guard let sent else {
            restore(sentRows, sentTyping, to: target, failure ?? "Couldn't send.")
            return false
        }
        lastUsed = sent.id
        UserDefaults.standard.set(sent.id, forKey: "island.lastSession")
        // A pick made while the request ran is the reader's, and outranks this one.
        if self.target == target { self.target = .session(sent) }
        return true
    }

    /// Where `files` are once `on` can read them. A remote machine cannot read a
    /// path on this Mac, so each is copied there first.
    private func landed(_ files: [String], on: UUID) async throws -> [String] {
        guard on != server, !files.isEmpty else { return files }
        guard let c = store.connection(on) else { throw DrayError("Not connected") }
        var paths: [String] = []
        for file in files {
            let url = URL(fileURLWithPath: file)
            paths.append(try await c.upload(url, name: url.lastPathComponent))
        }
        return paths
    }

    /// A send that failed behind its Sent comes back as the draft, on the
    /// session it was for, the panel open on it if the flash already closed it.
    /// A draft begun since for somewhere else is the reader's and is left
    /// alone, so the failed message goes to the clipboard instead of into it,
    /// each file as its path, since a label like `[Image 1]` would lose it.
    private func restore(_ sentRows: [Row], _ sentTyping: String, to dest: Target, _ why: String) {
        var why = why
        if target == dest || (rows.isEmpty && typing.isEmpty) {
            target = dest
            rows = sentRows + rows
            typing = typing.isEmpty ? sentTyping : sentTyping + " " + typing
        } else {
            NSPasteboard.general.clearContents()
            let text = (sentRows.map { $0.file ?? $0.text } + [sentTyping])
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
                .joined(separator: " ")
            NSPasteboard.general.setString(text, forType: .string)
            why += " The message is on the clipboard."
        }
        sent = false
        present()
        // Last: the draft's setters and opening the panel both clear it.
        notice = why
    }

    /// Says it went, then closes the panel, or turns to a card held while the
    /// reader was writing, since they are already here.
    private func flash(_ label: String) {
        sentLabel = label
        sent = true
        let visit = opens
        Task {
            try? await Task.sleep(for: .milliseconds(900))
            // A reopened panel is another visit, and a recording begun meanwhile is the reader's.
            guard opens == visit, self.sent, !listening else { return }
            if attention.isEmpty { hide() } else { sent = false }
        }
    }

    /// The app's `toISOString`, which the drafts list orders by.
    private static let stamp = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()

    /// ⌘S: the text becomes a draft in Dray's sidebar, a new task on the bar's
    /// picks, or on the pinned session's own settings when one is up. Drafts hold
    /// text alone, so a draft with an image in it is refused rather than half kept.
    func saveDraft() async {
        let text = prompt
        guard dictation == .idle, !sending, !saving, !rows.contains(where: \.pending),
              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, let target else { return }
        guard attachments.isEmpty else {
            notice = "Drafts hold text only. Remove the images to save one."
            return
        }
        saving = true
        defer { saving = false }
        var draft: [String: JSON] = [
            "id": .string(UUID().uuidString.lowercased()),
            "prompt": .string(text),
            "created": .string(Self.stamp.string(from: Date())),
        ]
        switch target {
        case .session(let k):
            guard let item = store.items[k] else { return }
            draft["projectPath"] = .string(qualified(item.projectPath, on: k.server))
            draft["harness"] = .string(item.harness)
            draft["model"] = .string(item.model)
            draft["effort"] = JSON(item.effort)
            draft["permissionMode"] = .string(item.permissionMode)
            draft["fast"] = .bool(item.fast ?? false)
            draft["useWorktree"] = .bool(item.worktreeName != nil || item.worktreeRemoved == true)
        case .new:
            guard let projectPath else {
                notice = "Pick a project first."
                return
            }
            draft["projectPath"] = .string(qualified(projectPath, on: pickedServer))
            draft["harness"] = .string(harness)
            draft["model"] = .string(modelId)
            draft["effort"] = JSON(effort)
            draft["permissionMode"] = .string(Picks.stanceFor(harness, stance))
            draft["fast"] = .bool(false)
            draft["useWorktree"] = .bool(worktree)
        }
        let savedRows = Set(rows.map(\.id)), savedTyping = typing
        do {
            let _: JSON = try await store.call(server, "create_draft", ["draft": .object(draft)])
        } catch {
            notice = error.localizedDescription
            return
        }
        rows.removeAll { savedRows.contains($0.id) }
        if typing == savedTyping { typing = "" }
        flash("Saved as draft")
    }

    /// `useSessions.ts`'s argument set for a new session, from the bar's picks.
    private func create(_ text: String, _ files: [String]) async -> SessionKey? {
        guard let checkout else {
            notice = "Pick a project first."
            return nil
        }
        let id = UUID().uuidString.lowercased()
        let on = checkout.server
        // Read before the upload's await: the reader may change a pick meanwhile.
        var args: [String: JSON] = [
                "sessionId": .string(id),
                "prompt": .string(text),
                "harness": .string(harness),
                "model": .string(modelId),
                "effort": JSON(effort),
                "permissionMode": .string(Picks.stanceFor(harness, stance)),
                "fast": .bool(false),
                "cwd": .string(checkout.project.path),
                // No branch picker here, so the server reads the checkout's own at creation.
                "branch": nil,
                "useWorktree": .bool(worktree),
                "worktreeName": nil,
                "baseRef": nil,
                "isNewSession": true,
                "device": .string(sendingDevice),
                "sentAt": sentAt(),
        ]
        do {
            args["attachmentPaths"] = .array(try await landed(files, on: on).map { .string($0) })
            let outcome: SendOutcome = try await store.call(on, "send_msg", args)
            if let item = outcome.snapshot { store.created(on, item) }
            return SessionKey(server: on, id: id)
        } catch {
            notice = error.localizedDescription
            return nil
        }
    }

    func addTyped() {
        let text = typing.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        rows.append(Row(text: text, said: false))
        typing = ""
    }

    // MARK: Dictation

    private struct Refusal: Decodable { let kind: String }
    private struct Outcome: Decodable {
        let kind: String
        let value: JSON?
    }

    /// Through the server to Dray's own recorder and model: one place sets up dictation.
    func startDictation() async {
        guard dictation == .idle else { return }
        dictation = .starting
        do {
            let refusal: Refusal? = try await store.call(server, "start_transcription")
            guard dictation == .starting else {
                if refusal == nil { _ = try? await store.call(server, "cancel_transcription", as: JSON.self) }
                return
            }
            if let refusal {
                dictation = .idle
                notice = refusal.kind == "needsModel"
                    ? "Pick a dictation model in Dray → Settings → Transcription."
                    : "Dray needs the microphone. Allow it in System Settings → Privacy & Security → Microphone."
                return
            }
            dictation = .recording
            listShown = false
            Sound.start?.playInBackground()
            Task { await pollLevel() }
        } catch {
            dictation = .idle
            notice = error.localizedDescription
        }
    }

    /// Whether the model answered: words, or a verdict that there were none.
    @discardableResult
    func stopDictation() async -> Bool {
        guard dictation == .recording else { return false }
        return await transcribe("stop_transcription", [:])
    }

    /// Runs the model again over the recording a failed run kept, so the words need not be said twice.
    func retryDictation() async {
        guard dictation == .idle, let path = retryPath else { return }
        await transcribe("retry_transcription", ["path": .string(path)])
    }

    @discardableResult
    private func transcribe(_ cmd: String, _ args: [String: JSON]) async -> Bool {
        dictation = .transcribing
        // Keys first, so the view's focus on going idle lands in a key window.
        defer {
            if shown, !holding { takeKeys() }
            dictation = .idle
        }
        do {
            return place(try await store.call(server, cmd, args, timeout: .seconds(180)))
        } catch {
            notice = error.localizedDescription
        }
        return false
    }

    /// The words so far, as a row before the screenshot about to join the
    /// draft; the microphone stays open for what is said about it. Silence
    /// before the shot is ordinary, so it says nothing.
    func cutDictation(before shot: UUID) async {
        guard dictation == .recording else { return }
        await cut("cut_transcription", [:], before: shot)
    }

    /// Runs a failed cut's recording again, into the place it was cut from.
    func retryCut() async {
        guard let lost = lostCut, !retryingCut else { return }
        retryingCut = true
        defer { retryingCut = false }
        await cut("retry_transcription", ["path": .string(lost.path)], before: lost.before)
    }

    private func cut(_ cmd: String, _ args: [String: JSON], before shot: UUID) async {
        do {
            let o: Outcome = try await store.call(server, cmd, args, timeout: .seconds(180))
            switch o.kind {
            case "text":
                lostCut = nil
                if let text = o.value?.string, !text.isEmpty {
                    rows.insert(Row(text: text, said: true), at: rows.firstIndex { $0.id == shot } ?? rows.endIndex)
                }
            case "empty", "noAudio":
                lostCut = nil
            default:
                if let path = o.value?["audioPath"]?.string {
                    lostCut = (path, shot)
                } else {
                    notice = o.value?["message"]?.string ?? "Dictation failed."
                }
            }
        } catch {
            notice = error.localizedDescription
        }
    }

    /// Whether the model answered: words become a row, every other outcome a notice.
    @discardableResult
    private func place(_ o: Outcome) -> Bool {
        switch o.kind {
        case "text":
            if let text = o.value?.string, !text.isEmpty {
                rows.append(Row(text: text, said: true))
                Sound.stop?.playInBackground()
            }
            return true
        case "empty":
            notice = "No words heard."
            return true
        case "needsModel": notice = "Pick a dictation model in Dray → Settings → Transcription."
        case "noAudio": notice = "Dray heard nothing. Check the microphone."
        default: notice = o.value?["message"]?.string ?? "Dictation failed."
        }
        // Set after the notice, whose own setter clears it.
        retryPath = o.value?["audioPath"]?.string
        return false
    }

    func toggleDictation() async {
        if dictation == .recording { await stopDictation() } else { await startDictation() }
    }

    /// Polled rather than pushed, as the composer's is: a missed reading is a dropped frame.
    private func pollLevel() async {
        while dictation == .recording {
            level = (try? await store.call(server, "transcription_level", as: Float.self)) ?? 0
            try? await Task.sleep(for: .milliseconds(50))
        }
        level = 0
    }
}

/// Dray's own dictation tones, so the two dictate alike, and the island's send.
enum Sound {
    static let start = NSSound(named: "dictate-start")
    static let stop = NSSound(named: "dictate-stop")
    static let done = NSSound(named: "notification")
    /// Shimmer lift from `demo/send-sound.html`, rendered at 25%.
    static let send = NSSound(named: "send")

    /// Silence playing while the panel is open. macOS powers the output down
    /// a few seconds after the last sound, and waking it put the send sound a
    /// beat behind its Sent; the panel is the only place that sound can come from.
    private static let silence: AVAudioEngine = {
        let engine = AVAudioEngine()
        _ = engine.mainMixerNode
        return engine
    }()

    static func keepAwake(_ on: Bool) {
        NSSound.queue.async {
            if on { try? silence.start() } else { silence.stop() }
        }
    }
}

extension NSSound {
    fileprivate static let queue = DispatchQueue(label: "island.sound", qos: .userInteractive)

    /// `play()` blocks until the output device is awake — 774ms measured on a
    /// send — so it runs off the main thread, where it held up the Sent it rang for.
    func playInBackground() {
        Self.queue.async { self.stop(); self.play() }
    }
}
