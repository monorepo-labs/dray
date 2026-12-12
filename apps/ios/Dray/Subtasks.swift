import SwiftUI
import ThinkingOrbs

/// Six arms from the centre, the first pointing up, clockwise, on the desktop's
/// 16-point box. `from` leaves a hole in the middle, which the spinner wants.
private struct Arms: Shape {
    var from: CGFloat = 0
    var only: Int? = nil

    func path(in rect: CGRect) -> Path {
        let s = min(rect.width, rect.height) / 16
        var p = Path()
        for i in 0..<6 where only == nil || only == i {
            let a = (-90 + Double(i) * 60) * .pi / 180
            func at(_ r: CGFloat) -> CGPoint { CGPoint(x: rect.midX + r * s * cos(a), y: rect.midY + r * s * sin(a)) }
            p.move(to: at(from))
            p.addLine(to: at(6))
        }
        return p
    }
}

/// The subtask mark: a task some other task started. The desktop's `SubtaskIcon`.
struct SubtaskGlyph: View {
    var size: CGFloat = 16

    var body: some View {
        Arms().stroke(style: StrokeStyle(lineWidth: 1.25 * size / 16, lineCap: .round))
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// On a task while one of its subtasks works: one bright arm, the rest fading
/// behind it, turned a sixth at a time. Nothing while they sit idle.
struct SubtaskSpinner: View {
    var size: CGFloat = 16
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.motionPaused) private var hidden

    var body: some View {
        TimelineView(.animation(minimumInterval: 0.15, paused: still || hidden)) { timeline in
            let step = Int(timeline.date.timeIntervalSinceReferenceDate / 0.15) % 6
            ZStack {
                ForEach(0..<6, id: \.self) { i in
                    // The arm before the lit one trails brightest, so the turn reads clockwise.
                    Arms(from: 1.5, only: i)
                        .stroke(style: StrokeStyle(lineWidth: 1.25 * size / 16, lineCap: .round))
                        .opacity(max(0.2, 1 - Double((6 - i) % 6) / 6))
                }
            }
            .rotationEffect(.degrees(Double(step) * 60))
        }
        .foregroundStyle(Theme.text)
        .frame(width: size, height: size)
        .accessibilityElement()
        .accessibilityLabel("Subtasks working")
    }
}

/// A subtask's mark as a way up: a tap opens the task that started it.
struct SubtaskMark: View {
    let parentTitle: String
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            SubtaskGlyph().foregroundStyle(Theme.secondary).frame(width: 22, height: 22).contentShape(.rect)
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityLabel("Subtask of \(parentTitle.isEmpty ? "Untitled" : parentTitle)")
    }
}

/// Rows drawn before "Show N more", as Waiting on you caps its own.
private let subtaskRowsShown = 2

/// Above a task's dock while it has unsettled subtasks, in Waiting on you's shape:
/// a row per direct subtask, the orb in the face's place while one works, the mark
/// otherwise. A tap opens it. The desktop's `Subtasks`.
struct SubtasksCard: View {
    @Environment(Store.self) private var store
    @Environment(\.openTask) private var openTask
    let rows: [SessionKey]
    @State private var all = false

    var body: some View {
        if !rows.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 6) {
                    Text("Subtasks").foregroundStyle(Theme.secondary)
                    if rows.count > 1 { Text("\(rows.count)").monospacedDigit().foregroundStyle(Theme.tertiary) }
                }
                .font(Theme.Font.footnote)
                .frame(height: 28)
                .padding(.leading, Theme.Space.s)
                .accessibilityElement(children: .combine)
                ForEach(rows.prefix(subtaskRowsShown), id: \.self, content: row)
                if rows.count > subtaskRowsShown {
                    Button { all = true } label: {
                        Text("Show \(rows.count - subtaskRowsShown) more")
                            .font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
                            .frame(maxWidth: .infinity, minHeight: 36)
                    }
                    .buttonStyle(RowButtonStyle())
                }
            }
            .padding(Theme.Space.xs)
            .overlay(RoundedRectangle(cornerRadius: Theme.Radius.lg, style: .continuous).strokeBorder(Theme.border))
            // The chat's last row: the transcript's row spacing down to the dock.
            .padding(.bottom, 28)
            .sheet(isPresented: $all) {
                NavigationStack {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) { ForEach(rows, id: \.self, content: row) }
                            .padding(Theme.Space.s)
                    }
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .principal) { CountTitle(title: "Subtasks", count: rows.count) }
                        ToolbarItem(placement: .primaryAction) { Button("Done") { all = false } }
                    }
                    .background(Theme.page.ignoresSafeArea())
                }
                .presentationDetents([.medium, .large])
                .presentationBackground(Theme.page)
            }
        }
    }

    private func row(_ key: SessionKey) -> some View {
        let item = store.task(key)
        let asking = store.isAsking(key)
        return Button {
            all = false
            openTask?(key)
        } label: {
            HStack(spacing: Theme.Space.m) {
                Group {
                    if item?.busy == true && !asking { Orb(.working, size: 24, label: "Working") }
                    else if store.inBackground(key) && !asking { Orb(.background, size: 24, label: "Background tasks running") }
                    else { SubtaskGlyph(size: 20).foregroundStyle(Theme.secondary) }
                }
                .frame(width: 24, height: 24)
                Text(item.map { $0.title.isEmpty ? "Untitled" : $0.title } ?? "Untitled")
                    .font(Theme.Font.subhead).foregroundStyle(Theme.text).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, Theme.Space.s)
            .padding(.vertical, Theme.Space.s)
            .contentShape(.rect)
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityIdentifier("subtaskRow")
    }
}
