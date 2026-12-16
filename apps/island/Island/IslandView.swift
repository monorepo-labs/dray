import SwiftUI

enum Field { case input, search }

/// Two cards: the composer, hanging from the notch or sitting above the Dock,
/// and the session list on its far side. The composer can carry the newest
/// turn; the whole transcript is Dray's.
struct IslandView: View {
    @Bindable var composer: Composer
    @Environment(Store.self) private var store
    @FocusState private var focus: Field?
    /// From the press, not from the microphone opening: the start is a round
    /// trip through Dray, and waiting on it read as the panel hesitating.
    private var recording: Bool { composer.listening }
    /// The card shrinks to what it holds: compact's orb and clock, or the word Sent.
    private var fits: Bool { (recording && composer.mode == .compact) || composer.sent }
    /// Expanded records as the orb alone, over whatever is beneath.
    private var bare: Bool { recording && composer.mode == .expanded }
    /// A refusal's flash wears red, where every other outcome is the card's own black.
    private var denied: Bool { composer.sent && composer.sentLabel == "Denied" }
    /// A file drag over the card, which says where it lands.
    @State private var dropping = false
    /// Mid-recording, the pointer over the card shows what can be done without stopping.
    @State private var cardHovered = false
    @State private var captureHovered = false
    /// Expanded recording shows its clock while the pointer is on the orb or the pill under it.
    @State private var orbHovered = false
    @State private var pillHovered = false
    /// The rows' height when expanded recording began, nil with none: rows
    /// arriving mid-recording (a screenshot) would otherwise grow the hidden
    /// list and push the orb down.
    @State private var rowsHeight: CGFloat?
    /// The idle orb and the recording one are one orb to the reader, so a start
    /// moves it into place rather than fading a second one in.
    @Namespace private var orbSpace
    /// Each pulse of the card, and which way the last one went.
    @State private var pulses = 0
    @State private var grows = true

    private func pulse(grow: Bool) {
        grows = grow
        pulses += 1
    }

    var body: some View {
        VStack(spacing: 8) {
            if composer.placement == .notch {
                stackedCard
                if composer.ask == nil { farSide }
            } else {
                if composer.ask == nil { farSide }
                stackedCard
            }
        }
        // Recording draws only the orb and the clock, so the card shrinks to them.
        .frame(width: fits ? nil : Composer.width)
        .fixedSize(horizontal: fits, vertical: true)
        // Grows out of the notch, or up out of the Dock's edge.
        .scaleEffect(composer.shown ? 1 : 0.5, anchor: composer.placement == .notch ? .top : .bottom)
        .opacity(composer.shown ? 1 : 0)
        .animation(composer.shown ? .spring(duration: 0.32, bounce: 0.2) : .easeIn(duration: 0.15), value: composer.shown)
        .allowsHitTesting(composer.shown)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: composer.placement == .notch ? .top : .bottom)
        .padding(.bottom, composer.placement == .bottom ? 12 + Composer.shadowRoom : 0)
        .animation(.snappy(duration: 0.25), value: fits)
        .animation(.snappy(duration: 0.25), value: composer.transcript)
        .animation(.snappy(duration: 0.25), value: composer.drawHint)
        // Out here, so the card's fill widens with the camera rather than snapping.
        .animation(.spring(duration: 0.3, bounce: 0.2), value: cardHovered)
        // Over the whole window, so a dropdown has the room below the cards too.
        .overlayPreferenceValue(MenuAnchors.self) { anchors in
            DropMenus(composer: composer, anchors: anchors, upward: composer.placement == .bottom)
        }
        .environment(\.colorScheme, .dark)
        .environment(\.motionPaused, !composer.onScreen)
        .onChange(of: composer.placement) { composer.reposition() }
        .onChange(of: composer.opens) { focus = .input }
        .onChange(of: focus) { composer.field = focus }
        // The input leaves the panel while recording, or sits there hidden, and
        // its focus goes either way.
        .onChange(of: composer.dictation) { focus = composer.listening ? nil : .input }
        .onChange(of: recording) {
            orbHovered = false
            pillHovered = false
        }
        .onChange(of: composer.rows.isEmpty) { if composer.rows.isEmpty, !recording { rowsHeight = nil } }
        // A panel hidden under the pointer never hears it leave, and would open
        // next time still hovered, the screenshot button up with nothing over it.
        .onChange(of: composer.shown) { if !composer.shown { cardHovered = false } }
        .onChange(of: composer.searches) {
            composer.listShown = true
            focus = .search
        }
        // A card opens with no field focused, so its keys are the card's; the input takes them back after.
        .onChange(of: composer.ask?.event.id) {
            focus = composer.ask == nil ? .input : nil
            // A card wants an answer; the picture would sit over it.
            if composer.ask != nil { composer.viewing = nil }
        }
        .onChange(of: composer.listShown) { if !composer.listShown { focus = .input } }
        .onChange(of: composer.typing) {
            if !composer.typing.isEmpty { composer.listShown = false }
        }
    }

    @ViewBuilder private var farSide: some View {
        if composer.listShown { SessionList(composer: composer, focus: $focus) }
    }

    /// The card, with the edges of the other waiting cards under it while one is up.
    private var stackedCard: some View {
        VStack(spacing: 0) {
            composerCard
            if !recording, !composer.sent, composer.ask != nil, composer.attention.count > 1 {
                // Faded under the list, not removed: re-inserted, the edges landed at the card's new
                // bottom at once and the card grew down to them.
                AskPeeks(count: composer.attention.count - 1)
                    .opacity(composer.listing ? 0 : 1)
                    .transition(.opacity)
            }
        }
        // No animation keyed on the count here: it wrapped the card too, so an answer or a dismiss
        // faded the old card out at full height beside the new one and the panel overshot.
    }

    private var composerCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            if recording, composer.mode == .compact {
                recordingBar
            } else if composer.sent {
                Label(composer.sentLabel, systemImage: denied ? "xmark" : "checkmark").font(.system(size: 13, weight: .semibold)).padding(.horizontal, 4)
            } else if !recording, let ask = composer.ask {
                AskCard(composer: composer, key: ask.key, event: ask.event)
                    .onAppear { composer.cardShown() }
            } else {
                draft
            }
        }
        .padding(12)
        .padding(.top, composer.notchHeight)
        .frame(maxWidth: .infinity, alignment: .leading)
        // A row leaving fades where it stood while the card shrinks under it; kept inside the
        // card. Not while bare: the recording orb grows past it.
        .clipShape(Rectangle().inset(by: bare ? -200 : 0))
        // A transcript image at the card's size, over everything on it.
        .overlay {
            if composer.viewing != nil {
                ImageViewer(composer: composer)
                    .padding(6)
                    .padding(.top, composer.notchHeight)
                    .environment(\.imageServer, store.connection(composer.key?.server ?? composer.server))
                    .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.15), value: composer.viewing)
        // Faded rather than removed, so it animates.
        .background {
            shape.fill((denied ? Color.red : .black).opacity(bare ? 0 : 1))
                // Keeps the edge visible on an all-black screen.
                .overlay { outline.stroke(.white.opacity(bare ? 0 : 0.12), lineWidth: 0.5) }
                .padding(.horizontal, composer.placement == .notch ? -NotchShape.ear : 0)
        }
        .shadow(color: .black.opacity(bare ? 0 : 0.35), radius: 12, y: 4)
        // What the orb leaves behind, fill and all, fades rather than blinking out.
        .animation(.easeOut(duration: 0.2), value: recording)
        .onHover { cardHovered = $0 }
        // A file dropped anywhere on the card rides the draft as a capture does.
        .overlay {
            if dropping {
                RoundedRectangle(cornerRadius: 14).fill(.white.opacity(0.1))
                    .allowsHitTesting(false)
                    .padding(6)
                    .padding(.top, composer.notchHeight)
                    .transition(.scale(scale: 0.9).combined(with: .opacity))
            }
        }
        .scaleEffect(dropping ? 1.04 : 1)
        .animation(.spring(duration: 0.3, bounce: 0.45), value: dropping)
        // The card growing — the transcript shown, the expanded layout — swells it past its
        // size and back; shrinking dips it.
        .keyframeAnimator(initialValue: 1.0, trigger: pulses) { card, scale in
            card.scaleEffect(scale, anchor: composer.placement == .notch ? .top : .bottom)
        } keyframes: { _ in
            KeyframeTrack {
                SpringKeyframe(grows ? 1.04 : 0.96, duration: 0.14)
                SpringKeyframe(1, duration: 0.4, spring: .bouncy)
            }
        }
        .onChange(of: composer.transcript) { pulse(grow: composer.transcript) }
        .onChange(of: composer.mode) { pulse(grow: composer.mode == .expanded) }
        .dropDestination(for: URL.self) { urls, _ in
            // The server skips a folder, so its row would send nothing.
            let files = urls.filter { $0.isFileURL && (try? $0.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == false }
            withAnimation(.spring(duration: 0.4, bounce: 0.5)) {
                composer.rows += files.map { Row(text: "", said: false, file: $0.path) }
            }
            if !files.isEmpty { NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .now) }
            return !files.isEmpty
        } isTargeted: {
            if $0, !dropping { NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now) }
            dropping = $0
        }
        .contextMenu {
            Picker("Position", selection: $composer.placement) {
                ForEach(Placement.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .pickerStyle(.inline)
            Picker("Layout", selection: $composer.mode) {
                ForEach(InputMode.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .pickerStyle(.inline)
            Divider()
            Toggle("Show Messages", isOn: $composer.transcript)
            Divider()
            Button("Quit Dray Island") { NSApp.terminate(nil) }
        }
        // A panel opened before a socket was up read nothing of that machine; read again once it is.
        .task(id: store.servers.filter { store.serverState[$0.id] == .connected }.map(\.id)) {
            if store.serverState[composer.server] == .connected, composer.target == .new { await composer.loadPicks() }
        }
    }

    /// Compact recording: the orb, which stops it, and the clock.
    /// Expanded records in place, in `input`. ⌘Esc throws it away.
    private var recordingBar: some View {
        HStack(spacing: 8) {
            MicButton(composer: composer, size: 24).matchedGeometryEffect(id: "orb", in: orbSpace)
            RecordingTimer(since: composer.recordingSince)
            tools.padding(.leading, 4)
        }
        .padding(.horizontal, 4)
    }

    /// The clock and the tools, under expanded's recording orb. The card's fill
    /// is gone there, so it carries its own.
    private var recordingPill: some View {
        HStack(spacing: 8) {
            if orbHovered || pillHovered { RecordingTimer(since: composer.recordingSince) }
            tools
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(.black, in: Capsule())
    }

    @ViewBuilder private var draft: some View {
        if !composer.listShown, let key = composer.key {
            // The list, not Dray: a title clicked without thinking must not switch apps,
            // and the arrows can't open the list over text. ⌘-click is the deliberate way to Dray.
            TitleRow(title: title, machine: store.machine(key.server), marks: store.marks(key), bot: store.bot(key), close: composer.closeHint,
                     list: { composer.searches += 1 },
                     openInApp: { Task { await composer.showInApp(key) } },
                     hint: composer.pinchHint ? (composer.transcript ? "Pinch to hide messages" : "Spread fingers to see messages") : nil)
                .gone(recording)
            if composer.transcript {
                IslandTranscript(key: key) { Task { await composer.showInApp(key) } }
                    .environment(\.viewImage) { composer.viewing = .init(images: $0, index: $1) }
                    // A view per session: an older page still loading for the last one
                    // lands in state nobody draws, not in this session's count.
                    .id(key)
                    // Gone before the input slides up through it.
                    .transition(.asymmetric(insertion: .opacity, removal: .opacity.animation(.easeOut(duration: 0.08))))
                    .gone(recording)
            }
        }
        if composer.target == .new { NewSessionBar(composer: composer).gone(recording) }
        if recording ? rowsHeight != nil : !composer.rows.isEmpty {
            // Three rows tall at most, then it scrolls, held at the newest.
            ViewThatFits(in: .vertical) {
                rowList
                ScrollView { rowList }.scrollIndicators(.never).defaultScrollAnchor(.bottom)
                    // Rows above the cap fade out under the card's black.
                    .overlay(alignment: .top) {
                        LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                            .frame(height: 28)
                            .allowsHitTesting(false)
                    }
            }
            .frame(maxHeight: 3 * 32 + 2 * 10)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { if !recording { rowsHeight = $0 } }
            .frame(height: recording ? rowsHeight : nil, alignment: .top)
            .gone(recording)
        }
        input
        if let alert = composer.boatAlerts.first {
            BoatLine(alert: alert, refused: composer.boatRefused,
                     extend: { minutes in await composer.extendBoat(alert, minutes: minutes) },
                     dismiss: { composer.dismissBoat(alert) })
                .gone(recording)
        }
        if let notice = composer.notice {
            HStack(spacing: 8) {
                Text(notice).font(.caption).foregroundStyle(.secondary)
                if composer.retryPath != nil {
                    Button("Retry") { Task { await composer.retryDictation() } }
                        .buttonStyle(.plain)
                        .font(.caption.weight(.semibold))
                }
            }
            .gone(recording)
        }
        if composer.lostCut != nil {
            HStack(spacing: 8) {
                Text("Speech before a screenshot didn't transcribe.").font(.caption).foregroundStyle(.secondary)
                Button("Retry") { Task { await composer.retryCut() } }
                    .disabled(composer.retryingCut)
                    .buttonStyle(.plain)
                    .font(.caption.weight(.semibold))
            }
            .gone(recording)
        }
    }

    private var rowList: some View {
        VStack(spacing: 10) {
            ForEach(groups, id: \.first) { ids in
                if ids.count == 1, let row = composer.rows.first(where: { $0.id == ids[0] }), let file = row.file {
                    FileRow(path: file, label: composer.label(row)) { remove(ids[0]) }
                        .id(ids[0])
                        .reorderable(ids[0], move)
                        .transition(.scale(scale: 0.8).combined(with: .opacity))
                } else if composer.rows.first(where: { $0.id == ids[0] })?.file != nil {
                    ScrollView(.horizontal) {
                        HStack(spacing: 8) {
                            ForEach(ids, id: \.self) { id in
                                if let row = composer.rows.first(where: { $0.id == id }), let file = row.file {
                                    FileTile(path: file, label: composer.label(row)) { remove(id) }
                                        .reorderable(id, move)
                                        .transition(.scale(scale: 0.6).combined(with: .opacity))
                                }
                            }
                        }
                    }
                    .scrollIndicators(.never)
                    .padding(8)
                    .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
                } else if let row = composer.rows.first(where: { $0.id == ids[0] }) {
                    RowView(row: binding(row)) { remove(ids[0]) }
                        .id(ids[0])
                        .reorderable(ids[0], move)
                }
            }
        }
    }

    /// Rows in order, files back to back sharing one line, each text row alone.
    private var groups: [[UUID]] {
        var out: [[UUID]] = []
        var lastWasFile = false
        for row in composer.rows where !row.pending {
            if row.file != nil, lastWasFile { out[out.count - 1].append(row.id) } else { out.append([row.id]) }
            lastWasFile = row.file != nil
        }
        return out
    }

    /// The id is taken by value: read through a binding inside `removeAll`, it
    /// reenters `rows` mid-mutation and Swift aborts.
    private func remove(_ id: UUID) { composer.rows.removeAll { $0.id == id } }

    /// Keyed by id, not index: a send empties `rows` while the panel animates
    /// shut, and a stale index binding reads past the end and Swift aborts.
    private func binding(_ row: Row) -> Binding<Row> {
        Binding(
            get: { composer.rows.first { $0.id == row.id } ?? row },
            set: { new in
                if let i = composer.rows.firstIndex(where: { $0.id == row.id }) { composer.rows[i] = new }
            }
        )
    }

    private var title: String {
        switch composer.target {
        case .session(let k): store.items[k]?.title ?? "Task"
        case .new, nil: "New task"
        }
    }

    private var shape: AnyShape {
        switch composer.placement {
        case .notch: AnyShape(NotchShape())
        case .bottom: AnyShape(RoundedRectangle(cornerRadius: 20))
        }
    }

    private var outline: AnyShape {
        switch composer.placement {
        case .notch: AnyShape(NotchShape(closed: false))
        case .bottom: AnyShape(RoundedRectangle(cornerRadius: 20).inset(by: 0.25))
        }
    }

    /// Expanded: the orb alone in the middle, input and send beneath it.
    /// Compact: all three in one row.
    @ViewBuilder private var input: some View {
        if composer.mode == .expanded {
            // One orb, drawn at its recording size and scaled down at rest, in a
            // 48 slot, so recording grows it about its own centre and moves nothing.
            MicButton(composer: composer, size: 80, lens: true)
                .scaleEffect(recording ? 1 : 48 / 80)
                .onHover { orbHovered = $0 }
                .frame(width: 48, height: 48)
            .animation(.easeOut(duration: 0.15), value: recording)
            // Behind the orb, so it slides down out from under it.
            .background(alignment: .top) {
                if recording, composer.drawHint || orbHovered || pillHovered {
                    recordingPill
                        // Reaches up across the gap to the orb, which overhangs
                        // the slot by 16, so the pointer crosses without leaving both.
                        .padding(.top, 8)
                        .contentShape(Rectangle())
                        .onHover { pillHovered = $0 }
                        .fixedSize()
                        .offset(y: 48 + 16 - 2)
                        .transition(.offset(y: -28))
                }
            }
            // The timing the hovered card's own change takes.
            .animation(.spring(duration: 0.3, bounce: 0.2), value: orbHovered || pillHovered)
            .frame(maxWidth: .infinity)
        }
        HStack(alignment: .center, spacing: 8) {
            if composer.mode == .compact { MicButton(composer: composer, size: 24).matchedGeometryEffect(id: "orb", in: orbSpace) }
            field
            capture
            send
        }
        .gone(recording)
    }

    private var field: some View {
        TextField("", text: $composer.typing, prompt: Text("\(ModifierTap.symbol) to speak, ⌘⏎ Queue, ⏎ Send").foregroundStyle(.white.opacity(0.3)), axis: .vertical)
            .textFieldStyle(.plain)
            .lineLimit(1...6)
            // Return sends from the panel's key monitor, never `onSubmit`: a text
            // field handed Return selects all its text when it ends editing.
            .focused($focus, equals: .input)
    }

    /// How to draw on the screen, until the reader has, and the screenshot on hover.
    @ViewBuilder private var tools: some View {
        if composer.drawHint {
            Text("Hold Shift to draw").font(.system(size: 12)).foregroundStyle(.white.opacity(0.5))
                .transition(.opacity)
        }
        if composer.mode == .expanded ? orbHovered || pillHovered : cardHovered {
            capture.transition(.scale.combined(with: .opacity))
        }
    }

    /// The camera, with its shortcut to its left on hover. Not while
    /// recording, where the pill has no room to spare.
    private var capture: some View {
        HStack(spacing: 6) {
            if captureHovered, !recording {
                Text("⌘ Shift 2").font(.system(size: 12)).foregroundStyle(.white.opacity(0.5))
                    .fixedSize()
                    .transition(.opacity)
            }
            Button {
                // The overlay comes up under the pointer, so neither hover hears it leave.
                cardHovered = false
                captureHovered = false
                orbHovered = false
                pillHovered = false
                composer.capture()
            } label: {
                Image(systemName: "camera.viewfinder").font(.title3).foregroundStyle(.white.opacity(captureHovered ? 0.8 : 0.6))
            }
            .buttonStyle(.plain)
            .onHover { h in withAnimation(.easeOut(duration: 0.15)) { captureHovered = h } }
        }
    }

    private var send: some View {
        Button {
            Task { await composer.send() }
        } label: {
            Image(systemName: "arrow.up.circle.fill").font(.title2)
        }
        .buttonStyle(.plain)
        .disabled(!composer.canSend || composer.sending)
        .help("Send (⏎)")
    }

    private func move(_ id: String?, before target: UUID) -> Bool {
        guard let id, let from = composer.rows.firstIndex(where: { $0.id.uuidString == id }),
              let to = composer.rows.firstIndex(where: { $0.id == target }), from != to else { return false }
        let row = composer.rows.remove(at: from)
        composer.rows.insert(row, at: to)
        return true
    }
}

/// One transcript image over the card, its neighbours peeking in at the sides
/// and the whole set under it. ←/→ or a sideways swipe slides to the next;
/// a click on a neighbour goes there, any other click or Esc closes.
private struct ImageViewer: View {
    let composer: Composer

    var body: some View {
        if let v = composer.viewing {
            let many = v.images.count > 1
            VStack(spacing: 8) {
                GeometryReader { geo in
                    // A fifth of the width left over, so a tenth of each neighbour shows.
                    let width = many ? geo.size.width * 0.8 : geo.size.width - 16
                    let gap: CGFloat = 8
                    HStack(spacing: gap) {
                        ForEach(Array(v.images.enumerated()), id: \.offset) { i, ref in
                            RemoteImage(ref: ref)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .frame(width: width, height: geo.size.height)
                                .opacity(i == v.index ? 1 : 0.4)
                                .contentShape(Rectangle())
                                .onTapGesture {
                                    if i == v.index { composer.viewing = nil } else { composer.viewing?.index = i }
                                }
                        }
                    }
                    .offset(x: (geo.size.width - width) / 2 - CGFloat(v.index) * (width + gap))
                    .animation(.spring(duration: 0.35, bounce: 0.15), value: v.index)
                }
                if many {
                    ThumbnailRow(spacing: 4) {
                        ForEach(Array(v.images.enumerated()), id: \.offset) { i, ref in
                            Button { composer.viewing?.index = i } label: {
                                RemoteImage(ref: ref, fill: true)
                                    .frame(width: 32, height: 32)
                                    .clipShape(RoundedRectangle(cornerRadius: 6))
                                    .opacity(i == v.index ? 1 : 0.45)
                                    .overlay {
                                        if i == v.index { RoundedRectangle(cornerRadius: 6).strokeBorder(.white, lineWidth: 1.5) }
                                    }
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 8)
                }
            }
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.black)
            .clipShape(RoundedRectangle(cornerRadius: 14))
            .contentShape(Rectangle())
            .onTapGesture { composer.viewing = nil }
        }
    }
}

/// Search over five visible rows, newest first; ↑/↓ and ⌘F are the panel's keys.
private struct SessionList: View {
    let composer: Composer
    var focus: FocusState<Field?>.Binding
    @Environment(Store.self) private var store
    static let rowHeight = SessionRow.height

    var body: some View {
        @Bindable var composer = composer
        let listed = composer.listed
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("", text: $composer.search, prompt: Text("Search tasks  ⌘F").foregroundStyle(.white.opacity(0.3)))
                    .textFieldStyle(.plain)
                    .focused(focus, equals: .search)
                Text("↑↓ navigate  ⏎ select").font(.system(size: 12)).foregroundStyle(.white.opacity(0.3))
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 2) {
                        ForEach(listed, id: \.key) { s in
                            SessionRow(title: s.item.title, project: s.item.project, marks: store.marks(s.key), selected: composer.key == s.key,
                                       bot: store.bot(s.key))
                                .id(s.key)
                                .onTapGesture {
                                    composer.pick(.session(s.key))
                                    composer.choose()
                                }
                        }
                    }
                    .padding([.horizontal, .bottom], 6)
                }
                .scrollIndicators(.never)
                .frame(height: Self.rowHeight * 5 + 2 * 4 + 6)
                .overlay {
                    if listed.isEmpty { Text("No tasks").foregroundStyle(.secondary) }
                }
                .onChange(of: composer.target) {
                    if let k = composer.key { proxy.scrollTo(k) }
                }
            }
        }
        .background(.black, in: RoundedRectangle(cornerRadius: 16))
        .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
    }
}

private extension View {
    /// Dragged by id onto another row to land before it.
    func reorderable(_ id: UUID, _ move: @escaping (String?, UUID) -> Bool) -> some View {
        draggable(id.uuidString).dropDestination(for: String.self) { ids, _ in move(ids.first, id) }
    }
}

/// A capture or a dropped file alone between text rows: thumbnail and label.
private struct FileRow: View {
    let path: String
    let label: String
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            if let image = NSImage(contentsOfFile: path) {
                Image(nsImage: image).resizable().scaledToFit()
                    .frame(maxHeight: 72, alignment: .leading)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            } else {
                Image(systemName: "doc").foregroundStyle(.secondary).frame(width: 16)
            }
            Text(label).lineLimit(1).truncationMode(.middle)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(action: remove) { Image(systemName: "xmark") }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("Remove")
        }
        .padding(8)
        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
    }
}

/// Files back to back, sharing one line: the image itself, or a page and its name.
private struct FileTile: View {
    let path: String
    let label: String
    let remove: () -> Void
    @State private var hover = false

    var body: some View {
        Group {
            if let image = NSImage(contentsOfFile: path) {
                Image(nsImage: image).resizable().scaledToFill()
            } else {
                VStack(spacing: 4) {
                    Image(systemName: "doc").font(.title3)
                    Text(label).font(.caption).lineLimit(1).truncationMode(.middle)
                }
                .foregroundStyle(.secondary)
                .padding(.horizontal, 8)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.white.opacity(0.06))
            }
        }
        .frame(width: 96, height: 64)
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(alignment: .topTrailing) {
            if hover {
                Button(action: remove) {
                    Image(systemName: "xmark.circle.fill").font(.title3)
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(.white, .black.opacity(0.7))
                }
                .buttonStyle(.plain)
                .padding(4)
                .help("Remove")
            }
        }
        .onHover { hover = $0 }
    }
}

/// One said or typed line, editable, since a model mishears.
private struct RowView: View {
    @Binding var row: Row
    let remove: () -> Void

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: row.said ? "waveform" : "text.cursor")
                .foregroundStyle(.secondary)
                .frame(width: 16)
            TextField("", text: $row.text, axis: .vertical)
                .textFieldStyle(.plain)
            Button(action: remove) { Image(systemName: "xmark") }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("Remove")
        }
        .padding(8)
        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
    }
}

/// The orb is the microphone: a click starts dictating, another stops it.
private struct MicButton: View {
    let composer: Composer
    /// 24 in the row, 48 as expanded mode's centre, larger still while it records there.
    let size: CGFloat
    /// The Siri-style glass ball, for the orb floating alone over the screen.
    var lens = false
    @Environment(Store.self) private var store

    var body: some View {
        Button {
            Task { await composer.toggleDictation() }
        } label: {
            Group {
                if let bot = composer.key.flatMap(store.bot) {
                    // Its own reply being read aloud moves the face as the voice does.
                    let speaking = composer.voice.state == .speaking && composer.voice.key == composer.key
                    ListeningFace(bot: bot, size: size, level: speaking ? composer.voice.level : composer.level,
                                  state: speaking ? .recording : composer.dictation)
                } else if lens {
                    LensOrb(size: size, level: composer.level, state: composer.dictation)
                } else {
                    VoiceOrb(size: size, level: composer.level, state: composer.dictation)
                }
            }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .disabled(composer.dictation == .transcribing)
        .help(composer.dictation == .recording ? "Stop dictating" : "Dictate")
    }
}

/// The pill's alert while the panel covers the pill.
struct BoatLine: View {
    let alert: BoatAlert
    /// Why the last Extend didn't take, the pill's own line.
    var refused: String? = nil
    /// Minutes.
    let extend: (Int) async -> Void
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                TimelineView(.periodic(from: .now, by: 1)) { _ in
                    Text(alert.sentence).font(.caption.monospacedDigit()).foregroundStyle(.secondary).lineLimit(1)
                }
                BoatExtendChoices(size: 11, extend: extend, dismiss: dismiss)
            }
            if let refused {
                Text(refused).font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

/// The pills, drawn in a window of their own that never takes the keys: the
/// panel hands the keys back by leaving the screen, and a pill drawn in it
/// blinked out with it for a moment on every close.
struct PillsView: View {
    @Bindable var composer: Composer
    @Environment(Store.self) private var store

    var body: some View {
        let anchor: UnitPoint = composer.placement == .notch ? .top : .bottom
        ZStack {
            if !composer.shown, composer.voice.state != .idle, let bot = composer.voice.bot {
                SpeakingPill(notch: composer.placement == .notch, notchHeight: composer.notchHeight, bot: bot, voice: composer.voice)
                    .transition(.scale(scale: 0.5, anchor: anchor).combined(with: .opacity))
            } else if !composer.shown, !composer.attention.isEmpty {
                AttentionPill(notch: composer.placement == .notch, notchHeight: composer.notchHeight,
                              count: composer.attention.count,
                              bot: composer.attention.count == 1 ? store.bot(composer.attention[0]) : nil,
                              glowing: composer.glowing) { composer.openCards() }
                    .transition(.scale(scale: 0.5, anchor: anchor).combined(with: .opacity))
            } else if !composer.shown, let alert = composer.boatAlerts.first {
                BoatPill(notch: composer.placement == .notch, notchHeight: composer.notchHeight,
                         alert: alert, refused: composer.boatRefused,
                         extend: { minutes in await composer.extendBoat(alert, minutes: minutes) },
                         dismiss: { composer.dismissBoat(alert) }, glowing: composer.glowing)
                    .transition(.scale(scale: 0.5, anchor: anchor).combined(with: .opacity))
            } else if !composer.shown, !composer.done.isEmpty {
                DonePill(notch: composer.placement == .notch, notchHeight: composer.notchHeight,
                         items: composer.done.reversed().map {
                             ($0, store.bot($0)?.name ?? store.items[$0]?.title ?? "", composer.notes[$0], composer.waiting[$0] ?? [])
                         },
                         glowing: composer.glowing,
                         open: { composer.openDone($0) },
                         openInApp: { composer.openDoneInApp($0) },
                         openTask: { composer.openWaiting($0, $1) },
                         merge: { await composer.mergeWaiting($0, $1, method: $2) },
                         hover: { composer.doneHovered = $0 })
                    .transition(.scale(scale: 0.5, anchor: anchor).combined(with: .opacity))
            }
        }
        .animation(.spring(duration: 0.32, bounce: 0.2), value: composer.attention.count)
        .animation(.spring(duration: 0.32, bounce: 0.2), value: composer.voice.state)
        .animation(.spring(duration: 0.32, bounce: 0.2), value: composer.done.count)
        .animation(.spring(duration: 0.32, bounce: 0.2), value: composer.boatAlerts.count)
        .animation(.easeIn(duration: 0.15), value: composer.shown)
        .animation(.easeOut(duration: composer.glowing ? 0.2 : 0.6), value: composer.glowing)
        // Where the card hangs from: the panel's top edge, or just above the Dock.
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: anchor == .top ? .top : .bottom)
        .padding(.bottom, composer.placement == .bottom ? 12 + Composer.shadowRoom : 0)
    }
}

/// A bot reading its reply aloud: its face moving with the voice. A click quiets it, as holding ⌃ does.
struct SpeakingPill: View {
    let notch: Bool
    let notchHeight: CGFloat
    let bot: Bot
    let voice: Voice

    var body: some View {
        Button { voice.stop() } label: {
            PillShell(notch: notch, notchHeight: notchHeight) {
                HStack(spacing: 10) {
                    ListeningFace(bot: bot, size: 30, level: voice.level, state: voice.state == .speaking ? .recording : .idle)
                    Text(voice.state == .loading ? "Getting the voice ready…" : bot.name)
                        .font(.system(size: 13, weight: .semibold)).lineLimit(1)
                        .foregroundStyle(.white)
                }
            }
        }
        .buttonStyle(.plain)
        .help("Stop speaking")
    }
}

private extension View {
    /// Kept in the layout but not drawn or clickable, so what stays does not move.
    func gone(_ hidden: Bool) -> some View {
        opacity(hidden ? 0 : 1).allowsHitTesting(!hidden)
    }
}
