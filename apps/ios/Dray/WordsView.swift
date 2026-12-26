import SwiftUI
import UIKit

/// A composer's text, which takes a pasted picture as well as words: SwiftUI's own text views offer
/// no Paste while only a picture is copied. `.focused` reaches it as it does `HeldField`.
struct WordsView: UIViewRepresentable {
    @Binding var text: String
    /// Grows with its words up to this many lines, then scrolls; nil fills what it is given.
    var lines: Int?
    /// The draft a pasted picture goes to; nil takes words alone.
    let key: SessionKey?

    func makeCoordinator() -> Coordinator { Coordinator($text) }

    func makeUIView(context: Context) -> TextView {
        let view = TextView()
        view.backgroundColor = .clear
        view.textColor = UIColor(Theme.text)
        view.tintColor = UIColor(Theme.accent)
        view.textContainerInset = .zero
        view.textContainer.lineFragmentPadding = 0
        view.keyboardDismissMode = .interactive
        view.delegate = context.coordinator
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return view
    }

    func updateUIView(_ view: TextView, context: Context) {
        context.coordinator.text = $text
        view.key = key
        let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(context.environment.dynamicTypeSize))
        let style = Theme.Font.body, font = UIFontMetrics(forTextStyle: style.style).scaledFont(for: .systemFont(ofSize: style.size), compatibleWith: traits)
        let spacing = NSMutableParagraphStyle()
        spacing.lineSpacing = style.spacing(traits)
        let look: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: UIColor(Theme.text), .paragraphStyle: spacing]
        // Never while it says the same: writing it back moves the caret and ends a word half composed.
        if view.text != text || view.font != font { view.attributedText = NSAttributedString(string: text, attributes: look) }
        view.typingAttributes = look
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: TextView, context: Context) -> CGSize? {
        guard let lines, let width = proposal.width, width.isFinite, width > 0 else { return nil }
        let line = (uiView.font?.lineHeight ?? 0) + Theme.Font.body.spacing()
        let whole = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: min(whole, line * CGFloat(lines)))
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var text: Binding<String>
        init(_ text: Binding<String>) { self.text = text }
        func textViewDidChange(_ view: UITextView) { text.wrappedValue = view.text }
    }

    final class TextView: UITextView {
        var key: SessionKey?

        /// Words win where both are copied, as on the desktop: cells from a sheet come with a picture of themselves.
        private var picture: Bool { key != nil && !UIPasteboard.general.hasStrings && UIPasteboard.general.hasImages }

        override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
            action == #selector(paste(_:)) && picture || super.canPerformAction(action, withSender: sender)
        }

        override func paste(_ sender: Any?) {
            guard picture, let key else { return super.paste(sender) }
            Attachments.shared.add(key, pasted: UIPasteboard.general.itemProviders)
        }
    }
}
