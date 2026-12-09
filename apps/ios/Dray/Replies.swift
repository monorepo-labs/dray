import SwiftUI
import UIKit

// Replies and open questions (#1937), the desktop's Replies.tsx and QuestionGlyph.tsx.

extension EnvironmentValues {
    /// Puts a reply in this chat's dock; nil where nothing can be sent.
    @Entry var reply: ((ReplyRef) -> Void)?
    /// Scrolls the chat to a message and borders it for a moment, for a sent reply's quote.
    @Entry var jumpTo: ((String) -> Void)?
    /// The message a quote just jumped to, bordered while set.
    @Entry var litMessage: String?
}

/// How far a swipe goes before letting go replies.
private let fireAt: CGFloat = 56

extension View {
    /// A swipe left to right replies, as a messenger's does: the view follows the finger off a
    /// reply icon held at its rest edge, a light tick marks the threshold, and it springs back.
    /// Nothing where `reply` is nil.
    func swipeToReply(_ reply: (() -> Void)?) -> some View { modifier(SwipeToReply(reply: reply)) }

    /// Names this view `id` for a quote's jump, and borders it while the jump lights it.
    func jumpTarget(_ id: String?, radius: CGFloat = Theme.Radius.xl, outset: CGFloat = 0) -> some View {
        modifier(JumpTarget(id: id, radius: radius, outset: outset))
    }
}

private struct SwipeToReply: ViewModifier {
    let reply: (() -> Void)?
    @State private var x: CGFloat = 0

    func body(content: Content) -> some View {
        if let reply {
            let shown = min(max((x - 12) / (fireAt - 12), 0), 1)
            content
                .offset(x: x)
                .background(alignment: .leading) {
                    Image(systemName: "arrowshape.turn.up.left.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.secondary)
                        .frame(width: 28, height: 28)
                        .background(Theme.raised, in: .circle)
                        .scaleEffect(0.6 + 0.4 * shown)
                        .opacity(shown)
                        .allowsHitTesting(false)
                }
                .modifier(SwipeSource(moved: { x = follow($0) }, ended: { dx in
                    if dx >= fireAt { reply() }
                    withAnimation(.spring(response: 0.32, dampingFraction: 0.72)) { x = 0 }
                }))
                .onChange(of: x >= fireAt) { _, past in if past { Haptic.tap() } }
                .accessibilityAction(named: "Reply", reply)
        } else {
            content
        }
    }

    /// Past the threshold the view drags heavy, so the tick reads as a catch.
    private func follow(_ dx: CGFloat) -> CGFloat {
        let t = max(0, dx)
        return t < fireAt ? t : fireAt + (t - fireAt) * 0.25
    }
}

/// The drag behind a swipe: how far right it has gone, and where it let go (0 for one cancelled).
private struct SwipeSource: ViewModifier {
    let moved: (CGFloat) -> Void
    let ended: (CGFloat) -> Void

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content.gesture(RightPan(moved: moved, ended: ended))
        } else {
            // ponytail: iOS 17 has no UIKit recogniser here, and its scroll may take the drag first.
            content.simultaneousGesture(
                DragGesture(minimumDistance: 12)
                    .onChanged { d in
                        if d.translation.width > abs(d.translation.height) * 1.5 { moved(d.translation.width) }
                    }
                    .onEnded { d in ended(d.translation.width > abs(d.translation.height) * 1.5 ? d.translation.width : 0) }
            )
        }
    }
}

/// A UIKit pan that takes a drag only once it reads as rightward, and that the chat's scroll
/// waits on: a SwiftUI drag inside the scroll view was cancelled by the scroll's own pan.
@available(iOS 18, *)
private struct RightPan: UIGestureRecognizerRepresentable {
    let moved: (CGFloat) -> Void
    let ended: (CGFloat) -> Void

    func makeUIGestureRecognizer(context: Context) -> Recognizer { Recognizer() }

    func handleUIGestureRecognizerAction(_ r: Recognizer, context: Context) {
        let dx = r.translation(in: r.view).x
        switch r.state {
        case .began, .changed: moved(dx)
        case .ended: ended(dx)
        case .cancelled, .failed: ended(0)
        default: break
        }
    }

    final class Recognizer: UIPanGestureRecognizer {
        private var start: CGPoint?

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            start = touches.first?.location(in: view)
            super.touchesBegan(touches, with: event)
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
            // Decided at the first few points: anything but rightward is the scroll's, or a code block's.
            if state == .possible, let start, let at = touches.first?.location(in: view) {
                let dx = at.x - start.x, dy = at.y - start.y
                if hypot(dx, dy) > 8, !(dx > 0 && dx > abs(dy) * 1.5) {
                    state = .failed
                    return
                }
            }
            super.touchesMoved(touches, with: event)
        }

        /// The scroll's pan waits for this one to fail, which a vertical drag does within a few points.
        override func shouldBeRequiredToFail(by other: UIGestureRecognizer) -> Bool {
            other is UIPanGestureRecognizer && other.view is UIScrollView
        }
    }
}

private struct JumpTarget: ViewModifier {
    let id: String?
    let radius: CGFloat
    let outset: CGFloat
    @Environment(\.litMessage) private var lit

    func body(content: Content) -> some View {
        if let id {
            let on = lit == id
            content
                .overlay {
                    // Instant on, eased off, as the desktop's `[data-lit]`.
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(Theme.text.opacity(0.32), lineWidth: 1.5)
                        .padding(-outset)
                        .opacity(on ? 1 : 0)
                        .animation(on ? nil : .easeOut(duration: 0.5), value: on)
                        .allowsHitTesting(false)
                }
                .id(id)
        } else {
            content
        }
    }
}

/// An open question's face in Waiting on you: the bot avatars' triangle with a question mark
/// in it, since a question has no asker to draw. The desktop's `QuestionGlyph`.
struct QuestionGlyph: View {
    var size: CGFloat = 32

    var body: some View {
        ZStack {
            Triangle().fill(Theme.text.opacity(0.8))
            Image(systemName: "questionmark")
                .font(.system(size: size * 0.3, weight: .heavy))
                .foregroundStyle(Theme.page)
                .offset(y: size * 0.1)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    /// Blobatar's rounded triangle, on the desktop's 100-point box.
    private struct Triangle: Shape {
        func path(in rect: CGRect) -> Path {
            let s = min(rect.width, rect.height) / 100
            func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: rect.minX + x * s, y: rect.minY + (y + 8) * s) }
            var path = Path()
            path.move(to: p(43.53, 22.74))
            path.addQuadCurve(to: p(55.69, 22.84), control: p(49.7, 12.53))
            path.addLine(to: p(76.05, 57.89))
            path.addQuadCurve(to: p(69.88, 68.1), control: p(82.04, 68.2))
            path.addLine(to: p(28.56, 67.76))
            path.addQuadCurve(to: p(22.57, 57.45), control: p(16.4, 67.66))
            path.closeSubpath()
            return path
        }
    }
}

/// Who or what a reply points at: the triangle for a question, the task's face for a task, nothing for a message.
struct ReplyMark: View {
    let reply: ReplyRef
    var size: CGFloat = 18

    var body: some View {
        if reply.questionId != nil {
            QuestionGlyph(size: size * 1.18)
        } else if let task = reply.taskId {
            BotFace(seed: task, size: size)
        }
    }
}

/// The dock's strip while it replies: what to, and × to stop replying.
struct ReplyStrip: View {
    let reply: ReplyRef
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: Theme.Space.s) {
            Image(systemName: "arrowshape.turn.up.left").font(Theme.Font.footnote.font).foregroundStyle(Theme.tertiary)
            ReplyMark(reply: reply)
            Text(reply.text).foregroundStyle(Theme.text.opacity(reply.need == nil ? 0.7 : 0.85)).lineLimit(1)
                .layoutPriority(reply.need == nil ? 0 : 1)
            if let need = reply.need { Text(need).foregroundStyle(Theme.secondary).lineLimit(1) }
            Spacer(minLength: 0)
            Button(action: cancel) {
                Image(systemName: "xmark").font(Theme.Font.footnoteStrong.font).foregroundStyle(Theme.tertiary)
                    .frame(width: 32, height: 32)
            }
            .accessibilityLabel("Stop replying")
        }
        .font(Theme.Font.footnote)
        .padding(.leading, Theme.Space.m)
        .padding(.trailing, 2)
        .frame(height: 38)
        .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.lg, style: .continuous))
        .accessibilityElement(children: .contain)
    }
}

/// The quote at the top of a sent reply's bubble. A tap jumps to the original where there is one.
struct ReplyQuote: View {
    @Environment(\.jumpTo) private var jumpTo
    let reply: ReplyRef

    var body: some View {
        let jump = reply.eventId.flatMap { id in jumpTo.map { go in { go(id) } } }
        Button { jump?() } label: {
            HStack(spacing: 6) {
                ReplyMark(reply: reply, size: 15)
                Text(reply.text).lineLimit(1)
                Spacer(minLength: 0)
            }
            .font(Theme.Font.footnote)
            .padding(.horizontal, Theme.Space.s)
            .padding(.vertical, 5)
            .background(Theme.onSent.opacity(0.1), in: .rect(cornerRadius: Theme.Radius.md, style: .continuous))
            .opacity(0.85)
        }
        .buttonStyle(RowButtonStyle())
        .disabled(jump == nil)
        .accessibilityLabel("Replying to: \(reply.text)")
    }
}
