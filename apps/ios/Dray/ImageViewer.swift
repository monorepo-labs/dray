import SwiftUI
import UIKit

extension EnvironmentValues {
    /// Opens the viewer on a picture among the rest of its turn's, set by the turn.
    @Entry var openImage: ((ImageRef) -> Void)?
}

/// Presents or retires the viewer's cover with no slide: the viewer fades itself.
@MainActor func instantly(_ change: () -> Void) {
    var t = Transaction()
    t.disablesAnimations = true
    withTransaction(t, change)
}

/// The pictures a viewer pages through, frozen at the tap: a live turn adding
/// one never moves the pages under the reader.
struct Gallery: Identifiable {
    let id = UUID()
    let shots: [Shot]
    let start: Int
    /// Pictures picked and not sent yet, read off the phone.
    var local: [ImageRef: URL] = [:]
    /// Takes one off its message: Remove stands where Share does, since nothing is sent yet.
    var remove: ((ImageRef) -> Void)?
}

extension View {
    /// The image viewer over everything while `gallery` is set.
    func imageViewer(_ gallery: Binding<Gallery?>) -> some View {
        modifier(ViewerCover(gallery: gallery))
    }
}

private struct ViewerCover: ViewModifier {
    @Environment(Store.self) private var store
    @Environment(\.imageServer) private var server
    @Binding var gallery: Gallery?

    func body(content: Content) -> some View {
        content.fullScreenCover(item: $gallery) { g in
            ImageViewer(shots: g.shots, start: g.start, store: store, server: server, local: g.local, remove: g.remove) {
                instantly { gallery = nil }
            }
            .presentationBackground(.clear)
            .environment(\.imageServer, server)
        }
    }
}

/// A turn's pictures, full screen: swipe to page, pinch or double-tap to zoom,
/// drag down to close. Bar and strip step aside while zoomed or dragged.
struct ImageViewer: View {
    let store: Store
    let server: Connection?
    let local: [ImageRef: URL]
    let remove: ((ImageRef) -> Void)?
    let close: () -> Void
    @State private var shots: [Shot]
    @State private var page: Int
    /// Whole pictures, held for as long as the viewer is up.
    @State private var images: [ImageRef: UIImage] = [:]
    /// What the transcript already drew, on the first frame and until the whole one is in.
    @State private var standIns: [ImageRef: UIImage]
    @State private var failed: Set<ImageRef> = []
    @State private var zoomed = false
    /// Decided on a drag's first move: sideways pages, up or down is a dismiss.
    @State private var axis: Axis?
    /// A paging drag's sideways travel, and a dismiss drag's.
    @State private var slide: CGFloat = 0
    @State private var drag: CGSize = .zero
    @State private var shown = false

    init(shots: [Shot], start: Int, store: Store, server: Connection?, local: [ImageRef: URL] = [:],
         remove: ((ImageRef) -> Void)? = nil, close: @escaping () -> Void) {
        _shots = State(initialValue: shots)
        self.store = store
        self.server = server
        self.local = local
        self.remove = remove
        self.close = close
        _page = State(initialValue: start)
        _standIns = State(initialValue: Dictionary(shots.compactMap { shot in
            ImageLoader.standIn(shot.ref, server).map { (shot.ref, $0) }
        }) { a, _ in a })
    }

    var body: some View {
        let current = min(page, shots.count - 1)
        let dragging = axis == .vertical
        let chrome = shown && !zoomed && !dragging
        // The page thins to `dim` as the picture is pulled a screen's half down.
        let pull = min(1, max(0, drag.height) / 400)
        ZStack {
            Theme.page.opacity(shown ? 1 - pull * (1 - Theme.Viewer.dim) : 0).ignoresSafeArea()
            pager(current, dragging: dragging).opacity(shown ? 1 : 0)
            VStack(spacing: 0) {
                bar(current)
                Spacer(minLength: 0)
                footer(current)
            }
            .opacity(chrome ? 1 : 0)
            .allowsHitTesting(chrome)
        }
        .statusBarHidden(!chrome)
        .animation(Theme.motion, value: chrome)
        .onAppear { withAnimation(Theme.motion) { shown = true } }
        // Each page on its own, so a slow link never holds up the rest. Only the one opened on
        // during the fade: decoding them all then drops frames.
        .task {
            let start = page
            await withTaskGroup(of: Void.self) { group in
                for i in shots.indices {
                    group.addTask { [ref = shots[i].ref] in
                        if i != start { try? await Task.sleep(for: .milliseconds(300)) }
                        // Closed meanwhile.
                        if !Task.isCancelled { await load(ref) }
                    }
                }
            }
        }
    }

    /// Pages side by side, slid by offset rather than a paging ScrollView, so one
    /// drag owns both paging and the pull to close and the two never split a touch.
    private func pager(_ current: Int, dragging: Bool) -> some View {
        GeometryReader { geo in
            HStack(spacing: 0) {
                ForEach(shots.indices, id: \.self) { i in
                    pageView(i, current: i == current, dragging: dragging)
                        .offset(i == current ? drag : .zero)
                        .frame(width: geo.size.width, height: geo.size.height)
                }
            }
            .offset(x: slide - CGFloat(current) * geo.size.width)
            .contentShape(.rect)
            // Zoomed, a drag is the picture's own pan.
            .gesture(pagerDrag(width: geo.size.width), including: zoomed ? .subviews : .all)
        }
        .ignoresSafeArea()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("image-pager")
    }

    private func picture(_ ref: ImageRef) -> UIImage? { images[ref] ?? standIns[ref] }

    @ViewBuilder
    private func pageView(_ i: Int, current: Bool, dragging: Bool) -> some View {
        if let image = picture(shots[i].ref) {
            ZoomingImage(image: image, rounded: current && dragging,
                         zoomed: current ? $zoomed : .constant(false))
                .shadow(color: current && dragging ? Theme.Viewer.shadow : .clear,
                        radius: Theme.Viewer.shadowRadius, y: Theme.Viewer.shadowY)
                .accessibilityLabel(shots[i].target ?? "Image")
        } else if failed.contains(shots[i].ref) {
            failure(shots[i].ref)
        } else {
            ProgressView().tint(Theme.tertiary)
        }
    }

    private func pagerDrag(width: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 12)
            .onChanged { g in
                let t = g.translation
                if axis == nil { axis = abs(t.width) > abs(t.height) ? .horizontal : .vertical }
                if axis == .vertical {
                    drag = t
                } else {
                    // Past either end it gives, a third as far.
                    let edge = (page == 0 && t.width > 0) || (page == shots.count - 1 && t.width < 0)
                    slide = edge ? t.width / 3 : t.width
                }
            }
            .onEnded { g in
                if axis == .vertical, g.translation.height > Theme.Viewer.dismissAt
                    || g.predictedEndTranslation.height > 2 * Theme.Viewer.dismissAt {
                    return dismiss(flinging: true)
                }
                let swing = g.predictedEndTranslation.width
                withAnimation(Theme.motion) {
                    if axis == .horizontal, swing < -width / 2 { page = min(page + 1, shots.count - 1) }
                    if axis == .horizontal, swing > width / 2 { page = max(page - 1, 0) }
                    slide = 0
                    drag = .zero
                    axis = nil
                }
            }
    }

    private func dismiss(flinging: Bool = false) {
        withAnimation(Theme.motion) {
            if flinging { drag.height += 600 }
            shown = false
        } completion: {
            close()
        }
    }

    private func bar(_ current: Int) -> some View {
        HStack {
            Button { dismiss() } label: { Image(systemName: "xmark") }
                .buttonStyle(GlassCircleStyle())
                .accessibilityLabel("Close")
            Spacer()
            if shots.count > 1 {
                Text("\(current + 1) of \(shots.count)")
                    .font(Theme.Font.subhead)
                    .monospacedDigit()
                    .foregroundStyle(Theme.text)
            }
            Spacer()
            if let remove {
                Button { take(current, remove) } label: { Image(systemName: "trash") }
                    .buttonStyle(GlassCircleStyle())
                    .accessibilityLabel("Remove")
            } else if let image = images[shots[current].ref] {
                let name = shots[current].target ?? "Image"
                ShareLink(item: Image(uiImage: image), preview: SharePreview(name, image: Image(uiImage: image))) {
                    Image(systemName: "square.and.arrow.up")
                }
                .buttonStyle(GlassCircleStyle())
                .accessibilityLabel("Share")
            } else {
                // Only the whole picture is worth sharing. Not dimmed for the moment it takes.
                let coming = standIns[shots[current].ref] != nil && !failed.contains(shots[current].ref)
                Button {} label: { Image(systemName: "square.and.arrow.up") }
                    .buttonStyle(GlassCircleStyle())
                    .disabled(!coming)
                    .accessibilityLabel("Share")
            }
        }
        .padding(.horizontal, Theme.Space.l)
        .frame(height: Theme.Viewer.bar)
    }

    private func footer(_ current: Int) -> some View {
        VStack(spacing: Theme.Viewer.stripGap) {
            if shots.count > 1 { strip(current) }
            let shot = shots[current]
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(shot.verb).foregroundStyle(Theme.secondary)
                if let target = shot.target {
                    Text(target).foregroundStyle(Theme.tertiary).lineLimit(1).truncationMode(.middle)
                }
            }
            .font(Theme.Font.footnote)
            .padding(.horizontal, Theme.Space.l)
        }
        .padding(.bottom, Theme.Viewer.foot)
    }

    /// Every picture in the turn, the current one ringed; a tap jumps to it.
    private func strip(_ current: Int) -> some View {
        ScrollViewReader { proxy in
            ViewThatFits(in: .horizontal) {
                thumbs(current)
                ScrollView(.horizontal) { thumbs(current) }.scrollIndicators(.never)
            }
            .onChange(of: current, initial: true) { withAnimation(Theme.motion) { proxy.scrollTo(current, anchor: .center) } }
        }
    }

    private func thumbs(_ current: Int) -> some View {
        HStack(spacing: Theme.Space.s) {
            ForEach(shots.indices, id: \.self) { i in
                Button {
                    withAnimation(Theme.motion) { page = i }
                } label: {
                    thumb(i, current: i == current)
                }
                .buttonStyle(.plain)
                .id(i)
                .accessibilityLabel("Image \(i + 1) of \(shots.count)")
                .accessibilityAddTraits(i == current ? .isSelected : [])
            }
        }
        // Room for the ring, which a scrolling strip would otherwise clip.
        .padding(Theme.Viewer.ringGap + Theme.Viewer.ring)
    }

    private func thumb(_ i: Int, current: Bool) -> some View {
        let radius = Theme.Radius.sm, gap = Theme.Viewer.ringGap, ring = Theme.Viewer.ring
        return Group {
            if let image = picture(shots[i].ref) {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Theme.card.overlay {
                    if failed.contains(shots[i].ref) {
                        Image(systemName: "photo").font(Theme.Viewer.thumbMark).foregroundStyle(Theme.tertiary)
                    }
                }
            }
        }
        .frame(width: Theme.Viewer.thumb, height: Theme.Viewer.thumb)
        .clipShape(.rect(cornerRadius: radius, style: .continuous))
        .opacity(current ? 1 : Theme.Viewer.dim)
        .background {
            if current {
                ZStack {
                    RoundedRectangle(cornerRadius: radius + gap + ring, style: .continuous)
                        .fill(Theme.text).padding(-(gap + ring))
                    RoundedRectangle(cornerRadius: radius + gap, style: .continuous)
                        .fill(Theme.page).padding(-gap)
                }
            }
        }
    }

    private func failure(_ ref: ImageRef) -> some View {
        VStack(spacing: 14) {
            Image(systemName: "photo").font(Theme.Viewer.mark).foregroundStyle(Theme.tertiary)
            VStack(spacing: 2) {
                Text("Couldn't load image").font(Theme.Font.headline).foregroundStyle(Theme.text)
                Text(reason(ref)).font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
                    .multilineTextAlignment(.center)
            }
            Button { Task { await load(ref) } } label: {
                Text("Try again")
                    .font(Theme.Font.pill)
                    .foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.Space.l)
                    .frame(height: Theme.Viewer.button)
                    .background(Theme.raised, in: Capsule())
            }
            .buttonStyle(.plain)
        }
        .padding(Theme.Space.xxl)
    }

    /// A path is read off its server, so a server away is the likely cause; a link stands alone.
    private func reason(_ ref: ImageRef) -> String {
        guard ref.path != nil || !(ref.url ?? "").hasPrefix("http") else { return "Its link didn't answer." }
        guard let id = server?.serverId else { return "Its server isn't connected." }
        return store.serverState[id] == .connected
            ? "\(store.name(of: id)) couldn't send it."
            : "\(store.name(of: id)) isn't reachable right now."
    }

    private func load(_ ref: ImageRef) async {
        failed.remove(ref)
        let image = if let file = local[ref] { await Attachments.picture(file, side: 3000) } else { await ImageLoader.load(ref, from: server) }
        if let image { images[ref] = image } else { failed.insert(ref) }
    }

    /// The last one takes the viewer with it.
    private func take(_ i: Int, _ remove: (ImageRef) -> Void) {
        let ref = shots[i].ref
        if shots.count == 1 {
            dismiss()
        } else {
            withAnimation(Theme.motion) {
                shots.remove(at: i)
                page = min(i, shots.count - 1)
            }
        }
        remove(ref)
    }
}

/// A round glass button over a picture: the viewer's Close and Share.
struct GlassCircleStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        let label = configuration.label
            .font(Theme.Viewer.glyph)
            .foregroundStyle(Theme.text)
            .frame(width: Theme.Viewer.thumb, height: Theme.Viewer.thumb)
        Group {
            if #available(iOS 26, *) {
                label.glassEffect(.regular.interactive(), in: .circle)
            } else {
                label.background(.ultraThinMaterial, in: Circle()).pressed(configuration.isPressed)
            }
        }
        .opacity(enabled ? 1 : Theme.Viewer.off)
    }
}

/// UIScrollView's own pinch, pan and bounce around one picture, fitted at rest.
private struct ZoomingImage: UIViewRepresentable {
    let image: UIImage
    /// Lifted off the page by a dismiss drag.
    let rounded: Bool
    @Binding var zoomed: Bool

    func makeUIView(context: Context) -> ZoomView { ZoomView() }

    func updateUIView(_ view: ZoomView, context: Context) {
        let binding = $zoomed
        view.onZoom = { if binding.wrappedValue != $0 { binding.wrappedValue = $0 } }
        if view.imageView.image !== image {
            // The whole picture taking its stand-in's place, which may already be zoomed.
            let same = view.imageView.image.map { abs($0.size.width / $0.size.height - image.size.width / image.size.height) < 0.02 } ?? false
            view.imageView.image = image
            if !same {
                view.setZoomScale(1, animated: false)
                view.setNeedsLayout()
            }
        }
        view.imageView.layer.cornerRadius = rounded ? Theme.Radius.lg : 0
    }
}

private final class ZoomView: UIScrollView, UIScrollViewDelegate {
    let imageView = UIImageView()
    var onZoom: (Bool) -> Void = { _ in }

    init() {
        super.init(frame: .zero)
        delegate = self
        maximumZoomScale = Theme.Viewer.maxZoom
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        decelerationRate = .fast
        imageView.clipsToBounds = true
        imageView.layer.cornerCurve = .continuous
        addSubview(imageView)
        panGestureRecognizer.isEnabled = false
        let tap = UITapGestureRecognizer(target: self, action: #selector(doubleTapped))
        tap.numberOfTapsRequired = 2
        addGestureRecognizer(tap)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        // Fitted only at rest: zoomed, the scroll view owns the frame.
        if zoomScale == 1, let size = imageView.image?.size, size.width > 0, size.height > 0, bounds.width > 0 {
            let s = min(bounds.width / size.width, bounds.height / size.height)
            let fitted = CGSize(width: size.width * s, height: size.height * s)
            if imageView.bounds.size != fitted {
                imageView.frame = CGRect(origin: .zero, size: fitted)
                contentSize = fitted
            }
        }
        center()
    }

    /// Smaller than the screen on an axis, the picture sits in its middle.
    private func center() {
        imageView.center = CGPoint(x: max(bounds.width, contentSize.width) / 2,
                                   y: max(bounds.height, contentSize.height) / 2)
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { imageView }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        center()
        let zoomed = zoomScale > 1.01
        // At rest there is nothing to pan, and the pager's drag must get the touch.
        panGestureRecognizer.isEnabled = zoomed
        onZoom(zoomed)
    }

    @objc private func doubleTapped(_ tap: UITapGestureRecognizer) {
        if zoomScale > 1 { return setZoomScale(1, animated: true) }
        let p = tap.location(in: imageView), scale: CGFloat = 2.5
        let size = CGSize(width: bounds.width / scale, height: bounds.height / scale)
        zoom(to: CGRect(x: p.x - size.width / 2, y: p.y - size.height / 2, width: size.width, height: size.height), animated: true)
    }
}
