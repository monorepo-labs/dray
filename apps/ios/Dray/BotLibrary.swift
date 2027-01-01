import QuickLook
import SafariServices
import SwiftUI
import UniformTypeIdentifiers

// A bot's Library (#1741) in its Tasks sheet: the desktop's LibrarySection.tsx and library.ts.

// MARK: Model

/// A bot's Library, as `list_library` answers it. `pinned` holds `doc:<rel>` and `item:<id>` keys, oldest pin first.
struct Library: Decodable {
    /// A file in the bot's `docs/` folder. `rel` is under `docs/`, `/`-separated; `title` a Markdown doc's first `# ` heading.
    struct Doc: Decodable {
        let path: String
        let rel: String
        let title: String?
        let modified: String
    }

    /// A link or a file the bot filed with `dray bot library add`. `kind` is `link` or `file`,
    /// a string so a later kind cannot fail the read; `target` the URL or the file's path.
    struct Item: Decodable {
        let id: String
        let kind: String
        let target: String
        let title: String?
        let added: String
    }

    var docs: [Doc] = []
    var items: [Item] = []
    var pinned: [String] = []

    init(docs: [Doc] = [], items: [Item] = [], pinned: [String] = []) {
        (self.docs, self.items, self.pinned) = (docs, items, pinned)
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        docs = try c.decodeIfPresent([Doc].self, forKey: .docs) ?? []
        items = try c.decodeIfPresent([Item].self, forKey: .items) ?? []
        pinned = try c.decodeIfPresent([String].self, forKey: .pinned) ?? []
    }

    private enum CodingKeys: String, CodingKey { case docs, items, pinned }
}

/// What a row draws its icon for. `file` is anything else.
enum LibraryKind { case doc, text, image, video, link, file }

/// What the filter splits by, in the menu's order. Text files go with docs: to a reader both are something to read.
enum LibraryGroup: String, CaseIterable, Identifiable {
    case docs = "Docs", links = "Links", images = "Images", videos = "Videos", files = "Files"
    var id: Self { self }
}

struct LibraryEntry: Identifiable, Equatable {
    /// `doc:<rel>` or `item:<id>`, which is also what a pin names.
    let key: String
    let kind: LibraryKind
    let name: String
    /// A doc's folder under `docs/`, a link's address, a filed file's folder; nil for a doc at the top of `docs/`.
    let place: String?
    /// RFC3339: a doc's last change, or when an item was filed.
    let at: String
    let pinned: Bool
    /// The URL for a link, the absolute path for anything else.
    let target: String
    /// Filed with `dray bot library add`, so it can be taken out again. A file in `docs/` is the bot's to delete.
    let filed: Bool
    var id: String { key }
    var group: LibraryGroup { libraryGroup(kind) }
}

func libraryKind(_ path: String) -> LibraryKind {
    switch (path as NSString).pathExtension.lowercased() {
    case "md", "markdown", "mdx", "pdf", "doc", "docx", "rtf", "odt", "pages": .doc
    case "txt", "log", "csv", "tsv": .text
    case "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "heic", "bmp", "ico": .image
    case "mp4", "mov", "webm", "mkv", "m4v", "avi", "m4a": .video
    default: .file
    }
}

func isMarkdown(_ path: String) -> Bool { ["md", "markdown", "mdx"].contains((path as NSString).pathExtension.lowercased()) }

func libraryGroup(_ kind: LibraryKind) -> LibraryGroup {
    switch kind {
    case .doc, .text: .docs
    case .link: .links
    case .image: .images
    case .video: .videos
    case .file: .files
    }
}

/// A link's host and path, without the scheme or a lone trailing slash.
func linkLabel(_ url: String) -> String {
    var s = url.replacing(/^https?:\/\//.ignoresCase(), with: "")
    if s.count > 1, s.hasSuffix("/"), !s.hasSuffix("//") { s.removeLast() }
    return s
}

/// The extension goes, as Attachments drops it: the icon already says it.
private func bare(_ file: String) -> String {
    guard let dot = file.lastIndex(of: "."), dot > file.startIndex, file.index(after: dot) < file.endIndex else { return file }
    return String(file[..<dot])
}

/// Every doc and filed item as one list: pinned first in the order they were pinned, then the rest newest first.
func libraryEntries(_ library: Library) -> [LibraryEntry] {
    let pinned = Set(library.pinned)
    let docs = library.docs.map { doc in
        let parts = doc.rel.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        let key = "doc:\(doc.rel)"
        return LibraryEntry(
            key: key, kind: libraryKind(doc.rel),
            name: doc.title.flatMap { $0.isEmpty ? nil : $0 } ?? bare(parts.last ?? doc.rel),
            place: parts.count > 1 ? parts.dropLast().joined(separator: "/") : nil,
            at: doc.modified, pinned: pinned.contains(key), target: doc.path, filed: false)
    }
    let items = library.items.map { item in
        let key = "item:\(item.id)"
        let link = item.kind == "link"
        let cut = item.target.lastIndex { $0 == "/" || $0 == "\\" }
        let dir = cut.map { String(item.target[..<$0]) } ?? ""
        let file = cut.map { String(item.target[item.target.index(after: $0)...]) } ?? item.target
        return LibraryEntry(
            key: key, kind: link ? .link : libraryKind(item.target),
            name: item.title.flatMap { $0.isEmpty ? nil : $0 } ?? (link ? linkLabel(item.target) : bare(file)),
            place: link ? linkLabel(item.target) : dir.isEmpty ? nil : dir,
            at: item.added, pinned: pinned.contains(key), target: item.target, filed: true)
    }
    let all = docs + items
    let order = Dictionary(library.pinned.enumerated().map { ($1, $0) }, uniquingKeysWith: { a, _ in a })
    let top = all.filter(\.pinned).sorted { order[$0.key, default: 0] < order[$1.key, default: 0] }
    let rest = all.filter { !$0.pinned }.sorted { (parseDate($0.at) ?? .distantPast) > (parseDate($1.at) ?? .distantPast) }
    return top + rest
}

/// The groups `entries` holds, in the filter's order.
func libraryGroups(_ entries: [LibraryEntry]) -> [LibraryGroup] {
    let present = Set(entries.map(\.group))
    return LibraryGroup.allCases.filter(present.contains)
}

/// `entries` under a filter (nil is all) and a search, every word of which must appear in the name or the place.
func narrow(_ entries: [LibraryEntry], _ filter: LibraryGroup?, _ query: String) -> [LibraryEntry] {
    let words = query.lowercased().split(whereSeparator: \.isWhitespace)
    return entries.filter { e in
        if let filter, e.group != filter { return false }
        let hay = "\(e.name) \(e.place ?? "")".lowercased()
        return words.allSatisfy { hay.contains($0) }
    }
}

// MARK: Section

/// Past this many items the section grows search and a filter, and shows this many at a time behind Load more.
private let libraryPage = 10

/// A bot's Library under its tasks: one row per doc or filed item, pinned on top. A tap opens
/// it; a long press offers Pin, Copy and Remove. Read on open, on every `library_changed`, on a
/// reconnect and once a minute, as the desktop reads it. Drawn only with something in it.
struct BotLibrary: View {
    @Environment(Store.self) private var store
    let server: UUID
    let botId: String
    @State private var library: Library?
    @State private var error: String?
    @State private var query = ""
    @State private var searching = false
    @State private var filter: LibraryGroup?
    @State private var shown = libraryPage
    /// The Markdown doc pushed over the sheet, by key, so one the bot deleted goes back to the list.
    @State private var opened: String?
    /// The row whose file is on its way to Quick Look.
    @State private var fetching: String?
    @State private var preview: URL?
    @State private var browsing: WebPage?

    var body: some View {
        let entries = library.map(libraryEntries) ?? []
        VStack(alignment: .leading, spacing: 0) {
            if !entries.isEmpty { section(entries) }
        }
        .task(id: "\(store.libraryRevision)|\(store.serverState[server] == .connected)") {
            while !Task.isCancelled {
                await read()
                try? await Task.sleep(for: .seconds(60))
            }
        }
        // The push takes the list off screen, which cancels its `.task`, so the doc reads it itself.
        .navigationDestination(item: $opened) { key in
            Group {
                if let e = entries.first(where: { $0.key == key }) {
                    LibraryDoc(server: server, entry: e)
                } else {
                    Color.clear.onAppear { opened = nil }
                }
            }
            .task(id: store.libraryRevision) { await read() }
        }
        .quickLookPreview($preview)
        .fullScreenCover(item: $browsing) { page in
            SafariView(url: page.url).ignoresSafeArea()
        }
    }

    @ViewBuilder private func section(_ entries: [LibraryEntry]) -> some View {
        let big = entries.count > libraryPage
        let groups = libraryGroups(entries)
        let filterable = big && groups.count > 1
        let picked = filter.flatMap { filterable && groups.contains($0) ? $0 : nil }
        let found = big ? narrow(entries, picked, query) : entries
        let visible = Array(found.prefix(shown))
        HStack(spacing: 6) {
            Text("Library")
            if entries.count > 1 { Text("\(entries.count)").foregroundStyle(Theme.tertiary).monospacedDigit() }
            // The pick is named beside the count, since the icon alone hides it.
            if let picked { Text("· \(picked.rawValue)").foregroundStyle(Theme.text) }
            Spacer(minLength: 0)
            if big {
                Button { withAnimation(Theme.motion) { searching.toggle() } } label: { headerIcon("magnifyingglass", on: searching || !query.isEmpty) }
                    .accessibilityLabel("Search")
            }
            if filterable {
                Menu {
                    Picker("Filter", selection: $filter) {
                        Label("All", systemImage: "square.grid.2x2").tag(LibraryGroup?.none)
                        ForEach(groups) { Label($0.rawValue, systemImage: groupIcon($0)).tag(Optional($0)) }
                    }
                } label: { headerIcon(picked == nil ? "line.3.horizontal.decrease" : "line.3.horizontal.decrease.circle.fill", on: picked != nil) }
                    .accessibilityLabel("Filter")
            }
        }
        .sectionHeading()
        if big && (searching || !query.isEmpty) {
            ListSearchField(prompt: "Search the library", text: $query, open: $searching)
                .padding(.horizontal, Theme.Space.m).padding(.bottom, Theme.Space.xs)
        }
        if let error {
            Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive)
                .padding(.horizontal, Theme.Space.m).padding(.bottom, Theme.Space.xs)
        }
        if visible.isEmpty {
            Text("Nothing matches.").font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                .padding(.horizontal, Theme.Space.m).padding(.vertical, Theme.Space.m)
        }
        ForEach(visible, content: row)
        if found.count > visible.count {
            Button { shown += libraryPage } label: {
                HStack(spacing: 10) {
                    tile { Image(systemName: "plus").font(.system(size: 12, weight: .semibold)).foregroundStyle(Theme.secondary) }
                    Text("Load more").font(Theme.Font.body).foregroundStyle(Theme.secondary)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, Theme.Space.m)
                .frame(height: 48)
            }
            .buttonStyle(RowButtonStyle())
        }
    }

    private func headerIcon(_ name: String, on: Bool) -> some View {
        Image(systemName: name).font(.system(size: 15, weight: .medium))
            .foregroundStyle(on ? Theme.text : Theme.secondary)
            .frame(width: 32, height: 28)
            .contentShape(.rect)
    }

    /// No date: the order already says newest first, under the pins.
    private func row(_ e: LibraryEntry) -> some View {
        Button { open(e) } label: {
            HStack(spacing: 10) {
                tile { kindIcon(e) }
                Text(e.name).font(Theme.Font.body).foregroundStyle(Theme.text).lineLimit(1)
                Spacer(minLength: 0)
                if fetching == e.key { ProgressView().controlSize(.small) }
                if e.pinned {
                    Image(systemName: "pin.fill").font(.system(size: 10)).foregroundStyle(Theme.tertiary)
                        .accessibilityLabel("Pinned")
                }
            }
            .padding(.horizontal, Theme.Space.m)
            .frame(height: 48)
        }
        .buttonStyle(RowButtonStyle())
        .contextMenu { menu(e) }
        .accessibilityIdentifier("libraryRow")
    }

    /// Where it lives heads the menu, which the desktop shows on hover and a phone row has no room for.
    @ViewBuilder private func menu(_ e: LibraryEntry) -> some View {
        let link = e.kind == .link
        let actions = Group {
            Button(e.pinned ? "Unpin" : "Pin", systemImage: e.pinned ? "pin.slash" : "pin") {
                Task { await act("set_library_pinned", ["key": .string(e.key), "pinned": .bool(!e.pinned)], e.pinned ? "Couldn't unpin it" : "Couldn't pin it") }
            }
            Button(link ? "Copy link" : "Copy path", systemImage: "doc.on.doc") { UIPasteboard.general.string = e.target }
        }
        if let place = e.place { Section(place) { actions } } else { actions }
        // A file in `docs/` is the bot's to delete, so only what it filed comes out here.
        if e.filed {
            Button("Remove", systemImage: "trash", role: .destructive) {
                Task { await act("remove_library_item", ["id": .string(String(e.key.dropFirst("item:".count)))], "Couldn't remove it") }
            }
        }
    }

    /// The icon's tile, filled on the sheet's card as Attachments' tiles are.
    private func tile(@ViewBuilder _ icon: () -> some View) -> some View {
        icon().frame(width: 28, height: 28)
            .background(Theme.raised, in: .rect(cornerRadius: 6, style: .continuous))
    }

    @ViewBuilder private func kindIcon(_ e: LibraryEntry) -> some View {
        switch e.kind {
        // The Files view's own icon for its type, as the desktop draws one.
        case .file: FileIcon(path: e.target).scaleEffect(0.9)
        default:
            Image(systemName: kindSymbol(e.kind)).font(.system(size: 13)).foregroundStyle(Theme.secondary)
        }
    }

    private func kindSymbol(_ kind: LibraryKind) -> String {
        switch kind {
        case .doc: "doc.text.fill"
        case .text: "doc.plaintext.fill"
        case .image: "photo.fill"
        case .video: "film.fill"
        case .link: "globe"
        case .file: "doc.fill"
        }
    }

    private func groupIcon(_ group: LibraryGroup) -> String {
        switch group {
        case .docs: "doc.text.fill"
        case .links: "globe"
        case .images: "photo.fill"
        case .videos: "film.fill"
        case .files: "doc.fill"
        }
    }

    /// A link goes to Safari's in-app view, or Safari itself for a scheme that view can't show;
    /// a Markdown doc opens over the sheet; anything else in Quick Look.
    private func open(_ e: LibraryEntry) {
        if e.kind == .link {
            guard let url = URL(string: e.target) else { error = "Couldn't open that link."; return }
            if ["http", "https"].contains(url.scheme?.lowercased()) {
                browsing = WebPage(url: url)
            } else {
                UIApplication.shared.open(url)
            }
        } else if isMarkdown(e.target) {
            opened = e.key
        } else {
            Task { await look(e) }
        }
    }

    private func look(_ e: LibraryEntry) async {
        guard fetching == nil else { return }
        fetching = e.key
        defer { fetching = nil }
        do {
            let file = try await fetchFile(e.target, server, store)
            error = nil
            if let file { preview = file }
        } catch {
            self.error = "Couldn't open \(e.name): \(sentence(error.localizedDescription))"
            Haptic.error()
        }
    }

    private func read() async {
        guard let read = try? await store.call(server, "list_library", ["botId": .string(botId)], as: Library.self) else { return }
        library = read
    }

    /// One that fails leaves its reason until the next succeeds; the list is read again either way.
    private func act(_ cmd: String, _ args: [String: JSON], _ failed: String) async {
        do {
            let _: JSON = try await store.call(server, cmd, args.merging(["botId": .string(botId)]) { a, _ in a })
            error = nil
            Haptic.tap()
        } catch {
            self.error = "\(failed): \(sentence(error.localizedDescription))"
            Haptic.error()
        }
        await read()
    }
}

/// Fetches a server's file through `read_file` for Quick Look; a video plays here instead, through
/// the server's `/file`, which `read_file` opened it on, and answers nil. The server hands over
/// text and pictures alone, so a PDF or anything else binary answers why it can't.
@MainActor func fetchFile(_ path: String, _ server: UUID, _ store: Store) async throws -> URL? {
    struct Body: Decodable { let kind: String; let text: String?; let dataUrl: String?; let path: String? }
    let body: Body = try await store.call(server, "read_file", ["path": .string(path)])
    if body.kind == "video" {
        guard let c = store.connection(server), let url = recordingURL(body.path ?? path, on: c) else { throw DrayError("The server is out of reach.") }
        playFullScreen(url)
        return nil
    }
    var name = (path as NSString).lastPathComponent
    let data: Data?
    switch body.kind {
    case "text":
        data = body.text.map { Data($0.utf8) }
        // Quick Look goes by the extension, and takes a `.ts` for a video and a `Makefile` for nothing.
        if UTType(filenameExtension: (name as NSString).pathExtension)?.conforms(to: .text) != true { name += ".txt" }
    case "image": data = body.dataUrl?.split(separator: ",", maxSplits: 1).last.flatMap { Data(base64Encoded: String($0)) }
    case "dir": throw DrayError("It's a folder.")
    default: data = nil
    }
    guard let data else { throw DrayError("Nothing to show.") }
    let dir = FileManager.default.temporaryDirectory.appending(path: "library/\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let file = dir.appending(path: name)
    try data.write(to: file)
    return file
}

private struct WebPage: Identifiable {
    let url: URL
    var id: URL { url }
}

/// Safari's in-app view. Its Close takes the cover down itself; clearing the binding as well
/// dismissed twice, and the second took the Tasks sheet with it.
private struct SafariView: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> SFSafariViewController { SFSafariViewController(url: url) }

    func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}

// MARK: Doc

/// A Markdown doc pushed over the Tasks sheet: Read draws it, Edit takes it as text, Save writes
/// it back. Save sends the text the editor opened on, and a file that moved meanwhile is not
/// overwritten but said so, with Reload to take the new text or Overwrite to keep the reader's.
/// A doc the bot rewrites is read again when the Library sees it move, unless the reader holds an edit.
struct LibraryDoc: View {
    @Environment(Store.self) private var store
    let server: UUID
    let entry: LibraryEntry
    /// The text as read, and the reader's edit of it; nil is unedited.
    @State private var base: String?
    @State private var draft: String?
    @State private var editing = false
    @State private var stale = false
    @State private var saving = false
    @State private var error: String?
    @State private var revision = 0

    private var changed: Bool { draft != nil && draft != base }

    var body: some View {
        VStack(spacing: 0) {
            Picker("Mode", selection: $editing) {
                Text("Read").tag(false)
                Text("Edit").tag(true)
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, Theme.Space.l)
            .padding(.vertical, Theme.Space.s)
            .disabled(base == nil)
            if stale { staleStrip }
            if let error {
                Text(error).font(Theme.Font.footnote).foregroundStyle(Theme.destructive)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Theme.Space.l).padding(.bottom, Theme.Space.xs)
            }
            if let text = draft ?? base {
                if editing {
                    // The getter reads state live: a value captured at render time is stale by the next keystroke.
                    TextEditor(text: Binding(get: { draft ?? base ?? "" }, set: { draft = $0 }))
                        .font(.system(size: 14, design: .monospaced))
                        .foregroundStyle(Theme.text)
                        .tint(Theme.accent)
                        .scrollContentBackground(.hidden)
                        .padding(Theme.Space.s)
                        .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.lg, style: .continuous))
                        .padding(.horizontal, Theme.Space.l)
                        .padding(.bottom, Theme.Space.l)
                        .accessibilityLabel("Doc text")
                } else {
                    ScrollView {
                        MarkdownText(text: text)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, Theme.Space.l)
                            .padding(.vertical, Theme.Space.s)
                    }
                }
            } else if error == nil {
                ProgressView().frame(maxHeight: .infinity)
            }
            Spacer(minLength: 0)
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle(entry.name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button { revision += 1 } label: { Image(systemName: "arrow.clockwise") }
                    .accessibilityLabel("Reload")
                    .disabled(changed)
                if changed {
                    Button { Task { await save(force: false) } } label: {
                        if saving { ProgressView().controlSize(.small) } else { Text("Save").fontWeight(.semibold) }
                    }
                    .disabled(saving)
                }
            }
        }
        .background(Theme.card.ignoresSafeArea())
        .task(id: "\(entry.at)|\(revision)") { await read() }
    }

    private var staleStrip: some View {
        HStack(spacing: Theme.Space.s) {
            Text("Changed on disk since you opened it.").font(Theme.Font.footnote).foregroundStyle(Theme.accent)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Reload") { draft = nil; stale = false; revision += 1 }
            Button("Overwrite") { Task { await save(force: true) } }
        }
        .font(Theme.Font.footnoteStrong)
        .foregroundStyle(Theme.text)
        .buttonStyle(.plain)
        .padding(.horizontal, Theme.Space.m)
        .padding(.vertical, Theme.Space.s)
        .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
        .padding(.horizontal, Theme.Space.l)
        .padding(.bottom, Theme.Space.s)
    }

    private func read() async {
        do {
            let text: String = try await store.call(server, "read_doc", ["path": .string(entry.target)])
            // Mid-save, a draft typed back to `base` is still an edit of what is being saved.
            if !changed, !saving { base = text; draft = nil; stale = false } else if text != base { stale = true }
            error = nil
        } catch {
            self.error = sentence(error.localizedDescription)
        }
    }

    private func save(force: Bool) async {
        guard let text = draft else { return }
        saving = true
        defer { saving = false }
        do {
            let outcome: String = try await store.call(server, "save_doc", [
                "path": .string(entry.target), "text": .string(text), "expect": force ? .null : base.map(JSON.string) ?? .null,
            ])
            if outcome == "stale" {
                stale = true
                Haptic.error()
            } else {
                base = text; stale = false; error = nil
                // The editor stays open meanwhile: what was typed since is the reader's.
                if draft == text { draft = nil }
                Haptic.success()
            }
        } catch {
            self.error = "Couldn't save it: \(sentence(error.localizedDescription))"
            Haptic.error()
        }
    }
}
