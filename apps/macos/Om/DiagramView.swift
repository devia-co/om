import ImageIO
import OmCore
import SwiftUI
import UniformTypeIdentifiers

/// What a reader saw in a picture: the description in prose and what the
/// reader was unsure of. The picture itself is what is looked at; a diagram
/// drawn again from the description is shown only on request, to check the
/// description against the picture.
struct PictureDescription: View {
    let model: AppModel
    let entry: Entry
    @State private var showsDrawing = false
    @State private var showsWords = false

    /// A reading is on its way.
    private var isBeingRead: Bool { entry.reading == .waiting || entry.reading == .running }

    var body: some View {
        if entry.description != nil || entry.reading == .failed {
            if isBeingRead {
                Text("Being read again…")
                    .italic()
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.readingagain")
            } else {
                Button("Read Again", systemImage: "arrow.clockwise") {
                    Task { await model.readAgain(entry) }
                }
                .accessibilityIdentifier("detail.readagain")
            }
        }
        if let description = entry.description {
            if let check = description.check {
                // The diagram drawn from the description was compared with
                // the picture by a reader, not by the owner (ADR 0063).
                if check.matches {
                    Label("Checked against the picture: the description matches it.", systemImage: "checkmark.seal")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("detail.check")
                } else {
                    Label("Checked against the picture: differences remain.", systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("detail.check")
                    ForEach(check.differences, id: \.self) { difference in
                        Text("Differs: \(difference)")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("detail.difference")
                    }
                }
            }
            // The words are kept and searched, and seldom read: folded away
            // until asked for.
            Button {
                showsWords.toggle()
            } label: {
                Label("What it shows", systemImage: showsWords ? "chevron.down" : "chevron.right")
                    .font(.headline)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("detail.showdescription")
            if showsWords {
                Text(description.text)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("detail.description")
                ForEach(description.doubts, id: \.self) { doubt in
                    Text("Unsure: \(doubt)")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("detail.doubt")
                }
                Text("Read by \(description.model)")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .accessibilityIdentifier("detail.reader")
                if let diagram = description.diagram {
                    Button(showsDrawing ? "Hide the Drawing" : "Draw It from the Description") {
                        showsDrawing.toggle()
                    }
                    .accessibilityIdentifier("detail.compare")
                    if showsDrawing {
                        DiagramView(diagram: diagram)
                    }
                }
            }
        } else if entry.reading == nil {
            // Added without being described: shown to no reader until asked.
            Button("Describe", systemImage: "text.viewfinder") {
                Task { await model.readAgain(entry) }
            }
            .accessibilityIdentifier("detail.describe")
        } else if isBeingRead {
            // True for as long as it takes, and for good on a server that
            // has no reader.
            Text("Waiting to be read.")
                .italic()
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("detail.reading")
            // Tried on this Mac and not read: what to put right, when the
            // reader said. It is tried again when the app next starts.
            if let why = Self.words(for: model.readingTroubles[entry.id]) {
                Text(why)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.reading.why")
            }
        } else if entry.reading == .failed {
            Text("The picture could not be read.")
                .italic()
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("detail.reading")
            // What to put right on this Mac, when the reader said.
            if let why = Self.words(for: model.readingTroubles[entry.id]) {
                Text(why)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.reading.why")
            }
        }
    }
}

/// A diagram drawn again from its data: every shape, line and word where it
/// was in the picture, scaled to the room there is. Always dark ink on white
/// paper, like the picture it came from, whatever the window's colours: the
/// fills a reader reports were chosen for a white page.
struct DiagramView: View {
    let diagram: Diagram

    private var wide: CGFloat { max(diagram.size.width, 1) }
    private var high: CGFloat { max(diagram.size.height, 1) }

    var body: some View {
        Canvas { context, size in
            let scale = size.width / wide
            for shape in diagram.shapes {
                draw(shape, in: &context, scale: scale)
            }
            for link in diagram.links {
                draw(link, in: &context, scale: scale)
            }
            for label in diagram.labels {
                let words = context.resolve(
                    Text(label.text).font(.system(size: label.size * scale)).foregroundStyle(colour(label.colour)))
                context.draw(words, at: label.at.applying(.init(scaleX: scale, y: scale)), anchor: .center)
            }
        }
        .aspectRatio(wide / high, contentMode: .fit)
        .frame(maxWidth: 1100)
        .background(Self.paper)
        .border(.quaternary)
        .accessibilityElement()
        .accessibilityLabel("Diagram")
        .accessibilityIdentifier("detail.diagram")
    }

    private static let paper = Color.white
    private static let ink = Color(red: 0.12, green: 0.14, blue: 0.16)

    /// A colour the core gives as `0xRRGGBB`; the usual ink when there is none.
    private func colour(_ given: UInt32?) -> Color {
        guard let given else { return Self.ink }
        return Color(
            red: Double((given >> 16) & 0xFF) / 255, green: Double((given >> 8) & 0xFF) / 255,
            blue: Double(given & 0xFF) / 255)
    }

    /// Lines are drawn to the drawing's size too, and never hair-thin.
    private func pen(dashed: Bool, scale: CGFloat) -> StrokeStyle {
        let width = max(diagram.textSize * scale / 9, 0.75)
        return StrokeStyle(lineWidth: width, lineJoin: .round, dash: dashed ? [width * 4, width * 3] : [])
    }

    private func draw(_ shape: Diagram.Shape, in context: inout GraphicsContext, scale: CGFloat) {
        let box = shape.frame.applying(.init(scaleX: scale, y: scale))
        let corner = min(min(box.width, box.height) / 6, diagram.textSize * scale * 0.6)
        let outline: Path =
            switch shape.outline {
            case "ellipse": Path(ellipseIn: box)
            case "diamond":
                Path { path in
                    path.move(to: CGPoint(x: box.midX, y: box.minY))
                    path.addLine(to: CGPoint(x: box.maxX, y: box.midY))
                    path.addLine(to: CGPoint(x: box.midX, y: box.maxY))
                    path.addLine(to: CGPoint(x: box.minX, y: box.midY))
                    path.closeSubpath()
                }
            case "rounded": Path(roundedRect: box, cornerRadius: corner)
            case "cylinder": Path(roundedRect: box, cornerRadius: min(box.width, box.height) / 3)
            default: Path(box)
            }
        if let fill = shape.fill {
            context.fill(outline, with: .color(colour(fill)))
        }
        context.stroke(outline, with: .color(colour(shape.stroke)), style: pen(dashed: shape.isDashed, scale: scale))
        guard !shape.lines.isEmpty else { return }
        let letters = shape.textSize * scale
        let step = letters * 1.25
        // A group's words are a title at its top left, out of the way of
        // what it holds; a box's are centred in it. Where there are
        // several lines the first is the name, and is heavier.
        for (index, line) in shape.lines.enumerated() {
            let weight: Font.Weight = index == 0 && shape.lines.count > 1 || shape.isGroup ? .semibold : .regular
            let own = index < shape.lineColours.count ? shape.lineColours[index] : nil
            let words = context.resolve(
                Text(line).font(.system(size: letters, weight: weight))
                    .foregroundStyle(shape.hasLightWords ? Self.paper : colour(own)))
            if shape.isGroup {
                let at = CGPoint(x: box.minX + letters * 0.6, y: box.minY + letters * 0.4 + CGFloat(index) * step)
                context.draw(words, at: at, anchor: .topLeading)
            } else {
                let down = (CGFloat(index) - CGFloat(shape.lines.count - 1) / 2) * step
                context.draw(words, at: CGPoint(x: box.midX, y: box.midY + down), anchor: .center)
            }
        }
    }

    private func draw(_ link: Diagram.Link, in context: inout GraphicsContext, scale: CGFloat) {
        let route = link.route.map { $0.applying(.init(scaleX: scale, y: scale)) }
        guard route.count >= 2 else { return }
        let ink = colour(link.stroke)
        var line = Path()
        line.addLines(route)
        context.stroke(line, with: .color(ink), style: pen(dashed: link.isDashed, scale: scale))
        let long = diagram.textSize * scale * 0.9
        if link.arrow == "end" || link.arrow == "both" {
            head(at: route[route.count - 1], from: route[route.count - 2], long: long, ink: ink, in: &context)
        }
        if link.arrow == "start" || link.arrow == "both" {
            head(at: route[0], from: route[1], long: long, ink: ink, in: &context)
        }
        guard let text = link.text else { return }
        // Where the reader saw them, or failing that on the middle of the
        // line.
        let from = route[(route.count - 1) / 2]
        let to = route[(route.count - 1) / 2 + 1]
        let middle =
            link.textAt.map { $0.applying(.init(scaleX: scale, y: scale)) }
            ?? CGPoint(x: (from.x + to.x) / 2, y: (from.y + to.y) / 2)
        let letters = diagram.textSize * scale
        guard let mark = link.textFill else {
            // Over a patch of paper so that the line does not cross them.
            let words = context.resolve(Text(text).font(.system(size: letters)).foregroundStyle(ink))
            let room = words.measure(in: CGSize(width: CGFloat.infinity, height: .infinity))
            let patch = CGRect(
                x: middle.x - room.width / 2 - 2, y: middle.y - room.height / 2, width: room.width + 4,
                height: room.height)
            context.fill(Path(roundedRect: patch, cornerRadius: 2), with: .color(Self.paper))
            context.draw(words, at: middle, anchor: .center)
            return
        }
        // On a mark of their own, as a numbered disc on an arrow is: a disc
        // for a letter or two, and a pill for more.
        let words = context.resolve(
            Text(text).font(.system(size: letters, weight: .semibold))
                .foregroundStyle(link.hasLightText ? Self.paper : Self.ink))
        let room = words.measure(in: CGSize(width: CGFloat.infinity, height: .infinity))
        let high = letters * 1.9
        let wide = max(high, room.width + letters)
        let disc = CGRect(x: middle.x - wide / 2, y: middle.y - high / 2, width: wide, height: high)
        context.fill(Path(roundedRect: disc, cornerRadius: high / 2), with: .color(colour(mark)))
        context.draw(words, at: middle, anchor: .center)
    }

    /// An arrowhead at `tip`, pointing the way the line arrives from `before`.
    private func head(
        at tip: CGPoint, from before: CGPoint, long: CGFloat, ink: Color, in context: inout GraphicsContext
    ) {
        let angle = atan2(tip.y - before.y, tip.x - before.x)
        let spread: CGFloat = 0.45
        var head = Path()
        head.move(to: tip)
        head.addLine(to: CGPoint(x: tip.x - long * cos(angle - spread), y: tip.y - long * sin(angle - spread)))
        head.addLine(to: CGPoint(x: tip.x - long * cos(angle + spread), y: tip.y - long * sin(angle + spread)))
        head.closeSubpath()
        context.fill(head, with: .color(ink))
    }
}

/// Draws a diagram off screen, as the window would, for its description to
/// be checked against the picture it came from.
struct CanvasDrawer: DiagramDrawer {
    @MainActor func picture(of diagram: Diagram) -> Data? {
        let renderer = ImageRenderer(content: DiagramView(diagram: diagram).frame(width: 1100))
        // Large enough for small words to be read.
        renderer.scale = 1.5
        let png = NSMutableData()
        guard
            let image = renderer.cgImage,
            let destination = CGImageDestinationCreateWithData(png, UTType.png.identifier as CFString, 1, nil)
        else { return nil }
        CGImageDestinationAddImage(destination, image, nil)
        return CGImageDestinationFinalize(destination) ? png as Data : nil
    }
}

extension PictureDescription {
    /// Why a picture was not read, in words, when that is known.
    static func words(for trouble: ReadingTrouble?) -> LocalizedStringKey? {
        switch trouble {
        case .noReader: "Claude Code is not installed on this Mac."
        case .notSignedIn: "Claude Code is not signed in on this Mac. Run “claude” in Terminal and sign in."
        case .outOfAllowance: "The Claude account has used up its allowance for now. Try again later."
        case .unknown, nil: nil
        }
    }
}
