import SwiftUI

/// A masked one-line field for a passphrase, secret or code. It takes no typing while disabled and keeps
/// its focus and the keyboard all the same. A `SecureField` drops both, on Return too, and one that takes
/// them back starts over at the next key.
struct HeldField: View {
    let prompt: String
    @Binding var text: String
    var returnKey = UIReturnKeyType.send
    let onSubmit: () -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        MaskedField(prompt: prompt, text: $text, returnKey: returnKey, busy: !enabled, onSubmit: onSubmit)
            .environment(\.isEnabled, true)
    }
}

/// A caller's `.focused` reaches the text field with nothing passed on here: SwiftUI makes a
/// representable's view first responder itself. `SecretFocusTests` holds it, by Return in `testGroup`
/// and by an opening sheet in `testSandboxKey`.
private struct MaskedField: UIViewRepresentable {
    let prompt: String
    @Binding var text: String
    let returnKey: UIReturnKeyType
    let busy: Bool
    let onSubmit: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextField {
        let view = UITextField()
        let style = Theme.Font.body
        view.font = UIFontMetrics(forTextStyle: style.style).scaledFont(for: .systemFont(ofSize: style.size))
        view.adjustsFontForContentSizeCategory = true
        view.textColor = UIColor(Theme.text)
        view.isSecureTextEntry = true
        // Not a password field's content type: no password manager offers to fill or save it.
        view.textContentType = .oneTimeCode
        view.autocapitalizationType = .none
        view.autocorrectionType = .no
        view.delegate = context.coordinator
        view.addTarget(context.coordinator, action: #selector(Coordinator.typed), for: .editingChanged)
        return view
    }

    func updateUIView(_ view: UITextField, context: Context) {
        context.coordinator.field = self
        if view.text != text { view.text = text }
        view.returnKeyType = returnKey
        view.attributedPlaceholder = NSAttributedString(string: prompt, attributes: [.foregroundColor: UIColor(Theme.tertiary)])
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextField, context: Context) -> CGSize? {
        let own = uiView.intrinsicContentSize
        return CGSize(width: proposal.replacingUnspecifiedDimensions(by: own).width, height: own.height)
    }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var field: MaskedField
        init(_ field: MaskedField) { self.field = field }

        @objc func typed(_ view: UITextField) { field.text = view.text ?? "" }

        func textField(_ view: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool { !field.busy }

        func textFieldShouldReturn(_ view: UITextField) -> Bool {
            field.onSubmit()
            return false
        }
    }
}

/// Why a try failed. It scrolls itself into view, since the keyboard stays up over a card's foot.
struct CardError: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).font(Theme.Font.footnote).foregroundStyle(Theme.destructive).background(ScrollsIntoView())
    }
}

/// Scrolls whatever it backs into view once, as it is first laid out.
private struct ScrollsIntoView: UIViewRepresentable {
    func makeUIView(context: Context) -> UIView { Mark() }
    func updateUIView(_ view: UIView, context: Context) {}

    private final class Mark: UIView {
        private var done = false

        override func layoutSubviews() {
            super.layoutSubviews()
            guard !done, window != nil, !bounds.isEmpty else { return }
            done = true
            // Once the scroll view has taken the new height.
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                var above = superview
                while let view = above, !(view is UIScrollView) { above = view.superview }
                guard let scroll = above as? UIScrollView else { return }
                scroll.scrollRectToVisible(convert(bounds.insetBy(dx: 0, dy: -Theme.Space.m), to: scroll), animated: true)
            }
        }
    }
}
