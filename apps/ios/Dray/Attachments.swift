import AVFoundation
import ImageIO
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// `attachments.rs`'s `MAX_UPLOAD_BYTES`, stated again so a tile refuses before a byte moves.
let maxUploadBytes: Int64 = 100 * 1024 * 1024

/// One thing picked for a message and not sent yet.
struct Attached: Identifiable {
    enum Kind { case picture, video, file }

    let id = UUID()
    var name: String
    var kind: Kind
    /// The phone's own copy; nil while it is read, and for one only the server holds.
    var file: URL?
    /// A copy the message's server already has: a queued message taken back.
    var remote: String?
    var thumb: UIImage?
    /// A video's, "0:14".
    var length: String?
    var size: Int64 = 0
    /// The library or the clipboard never handed it over; `Attachments.retry` asks again.
    var unread = false

    var large: Bool { size > maxUploadBytes }
}

/// Every composer's unsent attachments, by draft: the desktop's `useAttachments` and `uploads.ts`.
/// Each goes to the message's machine as it is picked, and the send names the machine's copy,
/// since an agent there can't read a path on the phone. In memory alone, as drafts are.
@MainActor @Observable
final class Attachments {
    static let shared = Attachments()

    enum Status: Equatable { case ready, uploading(Double), failed, large }

    private struct Slot: Hashable { let server: UUID, id: UUID }
    private struct Upload {
        let task: Task<String, Error>
        var sent = 0.0
        var landed = false
        var failed = false
    }

    private(set) var trays: [SessionKey: [Attached]] = [:]
    /// By server too: a new task's files follow it from machine to machine.
    private var uploads: [Slot: Upload] = [:]
    /// Pictures that landed too big for the server to send as one, which their paths alone don't say.
    private(set) var asFiles: Set<String> = []
    /// How to read each one again, kept while it has not been.
    @ObservationIgnored private var sources: [UUID: () async throws -> URL] = [:]

    private nonisolated static let folder = FileManager.default.temporaryDirectory.appending(path: "attached")

    init() {
        // Trays live in memory, so what a killed app left belongs to nothing now.
        try? FileManager.default.removeItem(at: Self.folder)
    }

    func items(_ key: SessionKey) -> [Attached] { trays[key] ?? [] }

    // MARK: Picking

    /// Puts a tile up at once, and fills it as `read` hands the file over, which for a photo
    /// still in iCloud can take a while. `photo` is a picture the reader means the agent to see,
    /// so it is made one the server takes; a file is left as it is, bar HEIC, which no agent reads.
    func add(_ key: SessionKey, name: String, kind: Attached.Kind, size: Int64 = 0, photo: Bool = false, read: @escaping () async throws -> URL) {
        let item = Attached(name: name, kind: kind, size: size)
        trays[key, default: []].append(item)
        guard !item.large else { return }
        sources[item.id] = {
            let url = try await read()
            return kind == .video ? url : await Self.sendable(url, photo: photo)
        }
        fill(item.id)
    }

    private func fill(_ id: UUID) {
        guard let read = sources[id] else { return }
        Task {
            do {
                let url = try await read()
                let look = await Self.look(url)
                guard change(id, {
                    $0.file = url
                    $0.name = url.lastPathComponent
                    $0.kind = look.kind
                    $0.size = look.size
                    $0.thumb = look.thumb
                    $0.length = look.length
                }) else { return Self.delete(url) }
                sources[id] = nil
            } catch {
                change(id) { $0.unread = true }
            }
        }
    }

    /// In whichever tray holds it, since a file still arriving may have moved to a saved draft's.
    /// False where the tile was taken off meanwhile.
    @discardableResult
    private func change(_ id: UUID, _ edit: (inout Attached) -> Void) -> Bool {
        for key in trays.keys {
            guard let i = trays[key]?.firstIndex(where: { $0.id == id }) else { continue }
            edit(&trays[key]![i])
            return true
        }
        return false
    }

    func remove(_ key: SessionKey, _ ids: Set<UUID>) {
        for item in items(key) where ids.contains(item.id) {
            sources[item.id] = nil
            for slot in uploads.keys where slot.id == item.id { uploads.removeValue(forKey: slot)?.task.cancel() }
            if let file = item.file { Self.delete(file) }
        }
        // One animation for the dock and the chat over it: with the dock's own alone, the chat was drawn
        // at its new end and took taps at its old one.
        withAnimation(Theme.motion) {
            trays[key]?.removeAll { ids.contains($0.id) }
            if trays[key]?.isEmpty == true { trays[key] = nil }
        }
    }

    func clear(_ key: SessionKey) { remove(key, Set(items(key).map(\.id))) }

    /// A queued message taken back: its files are on its server already.
    func putBack(_ key: SessionKey, _ paths: [String]) {
        let held = Set(items(key).compactMap(\.remote))
        for path in paths where !held.contains(path) {
            let name = (path as NSString).lastPathComponent
            trays[key, default: []].append(Attached(name: name, kind: asFiles.contains(path) ? .file : Self.kind(name), remote: path))
        }
    }

    /// Hands a tray to another draft, over whatever that one held.
    func move(_ from: SessionKey, to: SessionKey) {
        withAnimation(Theme.motion) {
            let items = trays.removeValue(forKey: from)
            clear(to)
            trays[to] = items
        }
    }

    // MARK: Uploading

    /// `server` nil is a machine that is not up until the send: a sandbox, or one asleep.
    func status(_ item: Attached, on server: UUID?) -> Status {
        if item.large { return .large }
        if item.unread { return .failed }
        if item.remote != nil { return .ready }
        guard item.file != nil else { return .uploading(0) }
        guard let server else { return .ready }
        guard let up = uploads[Slot(server: server, id: item.id)] else { return .uploading(0) }
        return up.failed ? .failed : up.landed ? .ready : .uploading(up.sent)
    }

    func ready(_ key: SessionKey, on server: UUID?) -> Bool {
        items(key).allSatisfy { status($0, on: server) == .ready }
    }

    /// Starts whatever has not been sent to `server`. A failed one is left for the reader's tap.
    func upload(_ key: SessionKey, to server: UUID, _ store: Store) {
        for item in items(key) where item.file != nil && !item.large { start(item, server, store) }
    }

    func retry(_ key: SessionKey, _ id: UUID, on server: UUID?, _ store: Store) {
        guard let item = items(key).first(where: { $0.id == id }) else { return }
        if item.unread {
            change(id) { $0.unread = false }
            return fill(id)
        }
        guard let server else { return }
        uploads[Slot(server: server, id: id)] = nil
        start(item, server, store)
    }

    @discardableResult
    private func start(_ item: Attached, _ server: UUID, _ store: Store) -> Task<String, Error> {
        let slot = Slot(server: server, id: item.id)
        if let up = uploads[slot] { return up.task }
        let task = Task {
            do {
                guard let file = item.file, let c = store.connection(server) else { throw DrayError("Not connected") }
                let path = try await c.upload(file, name: item.name) { sent in
                    Task { @MainActor in
                        // By hundredths: a big file reports thousands of times.
                        if let was = self.uploads[slot]?.sent, sent - was >= 0.01 { self.uploads[slot]?.sent = sent }
                    }
                }
                if item.kind == .file, Self.kind(item.name) == .picture { asFiles.insert(path) }
                uploads[slot]?.landed = true
                return path
            } catch {
                uploads[slot]?.failed = true
                throw error
            }
        }
        uploads[slot] = Upload(task: task)
        return task
    }

    /// What a send to `server` names, uploading whatever has not gone there yet.
    func paths(_ items: [Attached], on server: UUID, _ store: Store) async throws -> [String] {
        let tasks = items.map { item -> Task<String, Error>? in
            guard item.remote == nil else { return nil }
            let slot = Slot(server: server, id: item.id)
            // One that failed as a machine would not wake: the tray offers no retry there, so this send is it.
            if uploads[slot]?.failed == true { uploads[slot] = nil }
            return start(item, server, store)
        }
        var out: [String] = []
        for (item, task) in zip(items, tasks) {
            do {
                out.append(try await task?.value ?? item.remote ?? "")
            } catch {
                throw DrayError("\(item.name) didn't upload. \(error.localizedDescription)")
            }
        }
        return out
    }

    // MARK: Files

    nonisolated static func kind(_ name: String) -> Attached.Kind {
        guard let type = UTType(filenameExtension: (name as NSString).pathExtension) else { return .file }
        return types.contains(type) ? .picture : type.conforms(to: .movie) ? .video : .file
    }

    /// A place for one file under its own name, which is what the agent sees.
    nonisolated static func place(_ name: String) throws -> URL {
        let dir = folder.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appending(path: name)
    }

    private static func delete(_ file: URL) { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }

    /// `attachments.rs`'s `IMAGE_TYPES` and `MAX_IMAGE_BYTES`: anything else reaches the agent as a path, not a picture.
    private nonisolated static let types = [UTType.png, .jpeg, .gif, .webP]
    private nonisolated static let maxImageBytes = 5 * 1024 * 1024

    /// `url`, or a JPEG of it where the server would not send it as a picture: HEIC above all,
    /// one over its size, one past the 8000 pixels a side the API takes, or one whose upright is
    /// only a tag beside its pixels.
    nonisolated static func sendable(_ url: URL, photo: Bool) async -> URL {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let type = (CGImageSourceGetType(source) as String?).flatMap(UTType.init) else { return url }
        let about = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
        let side = max(about[kCGImagePropertyPixelWidth] as? Int ?? 0, about[kCGImagePropertyPixelHeight] as? Int ?? 0)
        let bytes = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        let named = UTType(filenameExtension: url.pathExtension)
        let fits = types.contains(type) && named.map(types.contains) == true && bytes <= maxImageBytes && side <= 8000
            && (about[kCGImagePropertyOrientation] as? Int ?? 1) == 1
        let heic = type.conforms(to: .heic) || type.conforms(to: .heif)
        guard photo ? !fits : heic else { return url }
        for (most, quality) in [(4096, 0.85), (4096, 0.6), (2048, 0.8)] {
            let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                                            kCGImageSourceThumbnailMaxPixelSize: min(most, max(side, 1))]
            let data = NSMutableData()
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
                  let out = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else { return url }
            CGImageDestinationAddImage(out, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
            guard CGImageDestinationFinalize(out) else { return url }
            guard data.length <= maxImageBytes else { continue }
            let jpeg = url.deletingPathExtension().appendingPathExtension("jpg")
            guard (try? data.write(to: jpeg, options: .atomic)) != nil else { return url }
            if jpeg != url { try? FileManager.default.removeItem(at: url) }
            return jpeg
        }
        return url
    }

    /// A picture no longer than `side` pixels, upright, without decoding it whole first.
    nonisolated static func picture(_ url: URL, side: Int) async -> UIImage? {
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                                        kCGImageSourceThumbnailMaxPixelSize: side]
        return CGImageSourceCreateWithURL(url as CFURL, nil)
            .flatMap { CGImageSourceCreateThumbnailAtIndex($0, 0, options as CFDictionary) }.map { UIImage(cgImage: $0) }
    }

    private nonisolated static func look(_ url: URL) async -> (kind: Attached.Kind, size: Int64, thumb: UIImage?, length: String?) {
        let size = Int64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        switch kind(url.lastPathComponent) {
        case .picture:
            // One that goes over as a file is drawn as a file, so the tile and the sent message agree.
            guard size <= maxImageBytes, let thumb = await picture(url, side: 240) else { return (.file, size, nil, nil) }
            return (.picture, size, thumb, nil)
        case .file: return (.file, size, nil, nil)
        case .video:
            let asset = AVURLAsset(url: url)
            let frames = AVAssetImageGenerator(asset: asset)
            frames.appliesPreferredTrackTransform = true
            frames.maximumSize = CGSize(width: 240, height: 240)
            let s = ((try? await asset.load(.duration)) ?? .zero).seconds
            let seconds = s.isFinite ? Int(s.rounded()) : 0
            let frame = try? await frames.image(at: .zero).image
            return (.video, size, frame.map { UIImage(cgImage: $0) }, String(format: "%d:%02d", seconds / 60, seconds % 60))
        }
    }
}

/// A photo or a video as the library keeps it, copied out before the picker takes it back.
private struct PickedMedia: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        // The picture first: a Live Photo is both.
        FileRepresentation(importedContentType: .image) { PickedMedia(url: try copy($0)) }
        FileRepresentation(importedContentType: .movie) { PickedMedia(url: try copy($0)) }
    }

    private static func copy(_ received: ReceivedTransferredFile) throws -> URL {
        let url = try Attachments.place(received.file.lastPathComponent)
        try FileManager.default.copyItem(at: received.file, to: url)
        return url
    }
}

extension Attachments {
    func add(_ key: SessionKey, photos: [PhotosPickerItem]) {
        for photo in photos {
            let video = !photo.supportedContentTypes.contains { $0.conforms(to: .image) }
            add(key, name: video ? "Video" : "Photo", kind: video ? .video : .picture, photo: true) {
                guard let media = try await photo.loadTransferable(type: PickedMedia.self) else { throw DrayError("The photo could not be read.") }
                return media.url
            }
        }
    }

    func add(_ key: SessionKey, files: [URL]) {
        for file in files {
            let open = file.startAccessingSecurityScopedResource()
            let size = Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
            if open { file.stopAccessingSecurityScopedResource() }
            add(key, name: file.lastPathComponent, kind: Self.kind(file.lastPathComponent), size: size) {
                let open = file.startAccessingSecurityScopedResource()
                defer { if open { file.stopAccessingSecurityScopedResource() } }
                return try await Task.detached {
                    let url = try Attachments.place(file.lastPathComponent)
                    // Coordinated, which is what has iCloud Drive or another provider fetch one not on the phone yet.
                    var refused: NSError?, copied: Result<Void, Error> = .success(())
                    NSFileCoordinator().coordinate(readingItemAt: file, options: .withoutChanges, error: &refused) { here in
                        copied = Result { try FileManager.default.copyItem(at: here, to: url) }
                    }
                    if let refused { throw refused }
                    try copied.get()
                    return url
                }.value
            }
        }
    }

    func add(_ key: SessionKey, shot: UIImage) {
        add(key, name: "Photo.jpg", kind: .picture, photo: true) {
            try await Task.detached {
                let url = try Attachments.place("Photo.jpg")
                guard let data = shot.jpegData(compressionQuality: 0.9) else { throw DrayError("The photo could not be read.") }
                try data.write(to: url)
                return url
            }.value
        }
    }

    /// The pictures among them, and nothing else.
    func add(_ key: SessionKey, pasted providers: [NSItemProvider]) {
        for provider in providers {
            guard let type = provider.registeredTypeIdentifiers.lazy.compactMap({ UTType($0) }).first(where: { $0.conforms(to: .image) }) else { continue }
            add(key, name: "Pasted image", kind: .picture, photo: true) {
                let data: Data = try await withCheckedThrowingContinuation { c in
                    _ = provider.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, error in
                        c.resume(with: data.map(Result.success) ?? .failure(error ?? DrayError("The picture could not be read.")))
                    }
                }
                let url = try Attachments.place("Pasted image." + (type.preferredFilenameExtension ?? "png"))
                try data.write(to: url)
                return url
            }
        }
    }
}

// MARK: Attach

/// The picks row's plus, and what it opens: the photo library, the camera, Files, and Paste
/// while a picture is copied.
struct AttachButton: View {
    let key: SessionKey
    /// Set before the keyboard goes for a picker, and unset once the picker closes: a sheet that
    /// closes with its keyboard would otherwise take the picker with it.
    var away: Binding<Bool> = .constant(false)
    private enum Source { case photos, camera, files }
    @State private var source: Source?
    @State private var photos: [PhotosPickerItem] = []
    @State private var denied = false

    var body: some View {
        AttachMenu(photos: { open(.photos) }, camera: { Task { await shoot() } }, files: { open(.files) }) {
            Attachments.shared.add(key, pasted: $0)
        }
        .frame(width: 44, height: 44)
        // 24 by 20 in the row, as `pickIcon`.
        .padding(.horizontal, -10)
        .padding(.vertical, -12)
        .onChange(of: source == nil) { if source == nil { away.wrappedValue = false } }
        .photosPicker(isPresented: showing(.photos), selection: $photos, selectionBehavior: .ordered,
                      matching: .any(of: [.images, .videos]), preferredItemEncoding: .current)
        // The system's own blue: on the app's white, the picker's numbers are white on white.
        .tint(Color(uiColor: .systemBlue))
        .onChange(of: photos) {
            guard !photos.isEmpty else { return }
            Attachments.shared.add(key, photos: photos)
            photos = []
        }
        .fileImporter(isPresented: showing(.files), allowedContentTypes: [.data], allowsMultipleSelection: true) {
            if case .success(let files) = $0 { Attachments.shared.add(key, files: files) }
        }
        .fullScreenCover(isPresented: showing(.camera)) {
            Camera { shot in
                if let shot { Attachments.shared.add(key, shot: shot) }
                source = nil
            }
            .ignoresSafeArea()
        }
        .alert("Dray can't use the camera", isPresented: $denied) {
            Button("Cancel", role: .cancel) {}
            Button("Settings") { UIApplication.shared.open(URL(string: UIApplication.openSettingsURLString)!) }
        }
    }

    private func open(_ s: Source) {
        away.wrappedValue = true
        source = s
    }

    private func shoot() async {
        guard await AVCaptureDevice.requestAccess(for: .video) else { return denied = true }
        open(.camera)
    }

    private func showing(_ s: Source) -> Binding<Bool> {
        Binding(get: { source == s }, set: { if !$0, source == s { source = nil } })
    }
}

/// UIKit's menu rather than SwiftUI's, for its Paste: iOS trusts an action named `.paste` with what is
/// copied, where any other button is refused or asks the reader first.
private struct AttachMenu: UIViewRepresentable {
    let photos: () -> Void
    let camera: () -> Void
    let files: () -> Void
    let paste: ([NSItemProvider]) -> Void

    func makeUIView(context: Context) -> UIButton {
        let button = UIButton(type: .system)
        button.setImage(UIImage(systemName: "plus", withConfiguration: UIImage.SymbolConfiguration(pointSize: 14, weight: .regular)), for: .normal)
        button.tintColor = UIColor(Theme.secondary)
        button.showsMenuAsPrimaryAction = true
        button.preferredMenuElementOrder = .fixed
        button.accessibilityLabel = "Attach"
        return button
    }

    func updateUIView(_ button: UIButton, context: Context) {
        // Built as it opens, so Paste is there only while a picture is copied. Asking that raises no prompt.
        button.menu = UIMenu(children: [UIDeferredMenuElement.uncached { done in
            func item(_ title: String, _ icon: String, _ act: @escaping () -> Void) -> UIAction {
                UIAction(title: title, image: UIImage(systemName: icon)) { _ in act() }
            }
            let shoot = item("Camera", "camera", camera)
            if !UIImagePickerController.isSourceTypeAvailable(.camera) { shoot.attributes = .disabled }
            var rows: [UIMenuElement] = [item("Photos", "photo", photos), shoot, item("Files", "folder", files)]
            if UIPasteboard.general.hasImages {
                rows.append(UIMenu(options: .displayInline, children: [
                    UIAction(title: "Paste", image: UIImage(systemName: "doc.on.clipboard"), identifier: .paste) { _ in
                        paste(UIPasteboard.general.itemProviders)
                    },
                ]))
            }
            done(rows)
        }])
    }
}

extension View {
    /// A bare icon in the picks row: 24 wide in the row, 44 to a finger.
    func pickIcon() -> some View {
        frame(width: 24, height: 20).contentShape(Rectangle().inset(by: -10))
    }
}

/// The system's camera, for one photo.
private struct Camera: UIViewControllerRepresentable {
    let done: (UIImage?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(done) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (UIImage?) -> Void
        init(_ done: @escaping (UIImage?) -> Void) { self.done = done }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            done(info[.originalImage] as? UIImage)
        }
        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }
    }
}

// MARK: Tiles

/// Whose tray a field or a sheet fills, and the machine it goes to: nil where that is not up until the send.
struct AttachScope {
    let key: SessionKey
    let server: UUID?
}

/// What is picked for `key`'s next message, in a row that runs edge to edge and scrolls sideways.
struct AttachTray: View {
    @Environment(Store.self) private var store
    let key: SessionKey
    /// The machine it goes to; nil where that is not up until the send.
    let server: UUID?
    var fill = Theme.card
    /// The insets of whatever holds the row, which it runs out over.
    var lead: CGFloat = 20
    var trail: CGFloat = 20
    var away: Binding<Bool> = .constant(false)
    @State private var gallery: Gallery?
    @State private var preview: URL?

    var body: some View {
        let items = Attachments.shared.items(key)
        ScrollView(.horizontal) {
            HStack(spacing: Theme.Space.s) {
                ForEach(items) { item in
                    let status = Attachments.shared.status(item, on: server)
                    AttachTile(item: item, status: status, fill: fill, tap: { tapped(item, status) }) {
                        Attachments.shared.remove(key, [item.id])
                    }
                }
            }
            .padding(.top, AttachTile.reach)
        }
        .scrollIndicators(.never)
        .contentMargins(.leading, lead, for: .scrollContent)
        .contentMargins(.trailing, trail, for: .scrollContent)
        .padding(.leading, -lead)
        .padding(.trailing, -trail)
        .frame(height: AttachTile.height + AttachTile.reach)
        .padding(.top, -AttachTile.reach)
        .imageViewer($gallery)
        .environment(\.imageServer, store.connection(key.server))
        .quickLookPreview($preview)
        .onChange(of: gallery == nil && preview == nil) { _, closed in if closed { away.wrappedValue = false } }
    }

    private func tapped(_ item: Attached, _ status: Attachments.Status) {
        switch status {
        case .large: return
        case .failed: Attachments.shared.retry(key, item.id, on: server, store)
        case .ready, .uploading:
            if item.kind == .picture {
                show(item)
            } else if let file = item.file {
                away.wrappedValue = true
                preview = file
            } else if let path = item.remote {
                Task {
                    guard let file = try? await fetchFile(path, key.server, store) else { return }
                    away.wrappedValue = true
                    preview = file
                }
            }
        }
    }

    /// The pictures alone, as the viewer pages a sent turn's.
    private func show(_ item: Attached) {
        let shown = Attachments.shared.items(key).filter { $0.kind == .picture && !$0.large && ($0.file ?? $0.remote.map { URL(filePath: $0) }) != nil }
        guard let start = shown.firstIndex(where: { $0.id == item.id }) else { return }
        func ref(_ a: Attached) -> ImageRef { ImageRef(path: a.remote, url: a.file?.absoluteString, mimeType: nil) }
        let ids = Dictionary(shown.map { (ref($0), $0.id) }) { a, _ in a }
        away.wrappedValue = true
        instantly {
            gallery = Gallery(shots: shown.map { Shot(ref: ref($0), verb: "Attached", target: $0.name) }, start: start,
                              local: Dictionary(shown.compactMap { a in a.file.map { (ref(a), $0) } }) { a, _ in a },
                              remove: { gone in if let id = ids[gone] { Attachments.shared.remove(key, [id]) } })
        }
    }
}

/// One picked thing: a picture or a video as itself, anything else as its glyph and name.
struct AttachTile: View {
    static let height: CGFloat = 56
    /// How far Remove takes a finger past the tile's corner.
    static let reach: CGFloat = 8
    let item: Attached
    let status: Attachments.Status
    let fill: Color
    let tap: () -> Void
    let remove: () -> Void

    private var bad: Bool { status == .failed || status == .large }
    /// Never going over, so it is named like a file, with what it weighs.
    private var picture: Bool { item.kind != .file && status != .large }

    var body: some View {
        Button(action: tap) {
            Group { if picture { media } else { named } }
                .frame(height: Self.height)
                .background(fill)
                .clipShape(.rect(cornerRadius: Theme.Radius.md, style: .continuous))
                .overlay {
                    let edge = RoundedRectangle(cornerRadius: Theme.Radius.md, style: .continuous)
                    if bad { edge.strokeBorder(Theme.destructive, lineWidth: 1.5) } else if !picture { edge.strokeBorder(Theme.border) }
                }
                .contentShape(.rect)
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityLabel(label)
        .accessibilityValue(value)
        .accessibilityIdentifier("attachment")
        .overlay(alignment: .topTrailing) {
            Button(action: remove) {
                Image(systemName: "xmark").font(.system(size: 9, weight: .heavy))
                    .foregroundStyle(picture ? .white : Theme.text)
                    .frame(width: 22, height: 22)
                    .background(picture ? Color.black.opacity(0.65) : Theme.text.opacity(0.12), in: Circle())
                    .padding(Theme.Space.xs + Self.reach)
                    .frame(width: 36, height: 36, alignment: .topTrailing)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Remove \(item.name)")
            // Out past the corner, so a tap in the middle of the tile opens it.
            .offset(x: Self.reach, y: -Self.reach)
        }
        .transition(.opacity.combined(with: .scale(scale: 0.9)))
    }

    private var label: String {
        switch status {
        case .failed: "Try \(item.name) again"
        case .large: "\(item.name), too large"
        default: "Open \(item.name)"
        }
    }

    private var value: String {
        if case .uploading(let sent) = status { return "Uploading, \(Int(sent * 100))%" }
        return item.length ?? ""
    }

    private var media: some View {
        ZStack(alignment: .bottomLeading) {
            Group {
                if let thumb = item.thumb {
                    Image(uiImage: thumb).resizable().scaledToFill()
                } else if let path = item.remote, item.kind == .picture {
                    RemoteImage(ref: ImageRef(path: path, url: nil, mimeType: nil),
                                room: CGSize(width: Self.height, height: Self.height), fill: true)
                } else {
                    Theme.raised
                }
            }
            .frame(width: Self.height, height: Self.height)
            if status != .ready { Theme.page.opacity(0.75) }
            switch status {
            case .uploading(let sent): UploadRing(of: sent, size: 22).foregroundStyle(Theme.text).padding(6)
            case .failed: again.foregroundStyle(Theme.destructive).padding(6)
            default:
                if item.kind == .video {
                    HStack(spacing: Theme.Space.xs) {
                        Image(systemName: "play.fill").font(.system(size: 9))
                        if let length = item.length { Text(length).font(.system(size: 12, weight: .semibold)).monospacedDigit() }
                    }
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6).padding(.top, 16).padding(.bottom, Theme.Space.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(LinearGradient(colors: [.clear, .black.opacity(0.75)], startPoint: .top, endPoint: .bottom))
                }
            }
        }
        .frame(width: Self.height, height: Self.height)
    }

    private var again: some View {
        Image(systemName: "arrow.clockwise").font(.system(size: 17, weight: .bold)).frame(width: 22, height: 22)
    }

    private var named: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                switch status {
                case .uploading(let sent): UploadRing(of: sent, size: 20).foregroundStyle(Theme.text)
                case .failed: again.foregroundStyle(Theme.destructive)
                case .large:
                    HStack(spacing: 6) {
                        Image(systemName: "exclamationmark.triangle").font(.system(size: 15, weight: .semibold))
                        Text("\((item.size + 1_048_575) / 1_048_576) / 100 MB").font(Theme.Font.footnoteStrong).monospacedDigit()
                    }
                    .foregroundStyle(Theme.destructive)
                    .fixedSize()
                case .ready: FileIcon(path: item.name).scaleEffect(1.25).frame(width: 20)
                }
            }
            .frame(height: 20)
            Spacer(minLength: 0)
            Text(item.name).font(Theme.Font.footnote).foregroundStyle(Theme.text).lineLimit(1)
        }
        .padding(.horizontal, Theme.Space.s)
        .padding(.vertical, 6)
        .frame(width: status == .large ? 156 : 140, alignment: .leading)
    }
}

private struct UploadRing: View {
    let of: Double
    let size: CGFloat

    init(of: Double, size: CGFloat) { (self.of, self.size) = (of, size) }

    var body: some View {
        let width = size * 3 / 28
        ZStack {
            Circle().stroke(lineWidth: width).opacity(0.3)
            Circle().trim(from: 0, to: of).stroke(style: StrokeStyle(lineWidth: width, lineCap: .round)).rotationEffect(.degrees(-90))
        }
        .padding(width / 2 + size * 1 / 28)
        .frame(width: size, height: size)
        .animation(.linear(duration: 0.2), value: of)
    }
}

/// Keeps a composer's picked things going to its machine for as long as it is on screen.
struct KeepsUploading: ViewModifier {
    @Environment(Store.self) private var store
    let key: SessionKey
    let server: UUID?

    func body(content: Content) -> some View {
        let up = server.map { store.serverState[$0] == .connected } ?? false
        let waiting = Attachments.shared.items(key).filter { $0.file != nil }.map(\.id)
        content.task(id: "\(server?.uuidString ?? "")|\(up)|\(waiting)") {
            guard let server, up, !waiting.isEmpty else { return }
            // The desktop's dwell: a new task stepping past several machines sends its files to none of them.
            if key == .newSession { try? await Task.sleep(for: .seconds(1)) }
            if !Task.isCancelled { Attachments.shared.upload(key, to: server, store) }
        }
    }
}
