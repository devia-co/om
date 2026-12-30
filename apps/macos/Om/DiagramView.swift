import OmCore
import SwiftUI

/// What a reader saw in a picture: the diagram drawn again when it is one,
/// the description in prose, and what the reader was unsure of.
struct PictureDescription: View {
    let entry: Entry

    var body: some View {
        if let description = entry.description {
            Text("What it shows")
                .font(.headline)
            if let diagram = description.diagram {
                DiagramView(diagram: diagram)
            }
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
        } else if entry.reading == .waiting || entry.reading == .running {
            // True for as long as it takes, and for good on a server that
            // has no reader.
            Text("Waiting to be read.")
                .italic()
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("detail.reading")
        } else if entry.reading == .failed {
            Text("The picture could not be read.")
                .italic()
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("detail.reading")
        }
    }
}

/// A diagram drawn again from its data: every shape, line and word where it
/// was in the picture, scaled to the room there is.
struct DiagramView: View {
    let diagram: Diagram

    private var wide: CGFloat { max(diagram.size.width, 1) }
    private var high: CGFloat { max(diagram.size.height, 1) }

    var body: some View {
        Canvas { context, size in
            let scale = size.width / wide
            // Words are sized to the drawing, not to the window: a line is
            // about a fiftieth of the drawing's height, and never unreadable.
            let letters = max(high * scale / 50, 7)
            for shape in diagram.shapes {
                draw(shape, in: &context, scale: scale, letters: letters)
            }
            for link in diagram.links {
                draw(link, in: &context, scale: scale, letters: letters)
            }
            for label in diagram.labels {
                write(
                    [label.text], around: label.at.applying(.init(scaleX: scale, y: scale)),
                    colour: colour(label.colour), letters: letters, in: &context)
            }
        }
        .aspectRatio(wide / high, contentMode: .fit)
        .frame(maxWidth: 900)
        .background(Self.paper)
        .border(.quaternary)
        .accessibilityElement()
        .accessibilityLabel("Diagram")
        .accessibilityIdentifier("detail.diagram")
    }

    private static let paper = Color(nsColor: .textBackgroundColor)
    private static let dashes: [CGFloat] = [6, 4]

    /// A colour the core gives as `0xRRGGBB`; the usual ink when there is none.
    private func colour(_ given: UInt32?) -> Color {
        guard let given else { return .primary }
        return Color(
            red: Double((given >> 16) & 0xFF) / 255, green: Double((given >> 8) & 0xFF) / 255,
            blue: Double(given & 0xFF) / 255)
    }

    private func pen(dashed: Bool) -> StrokeStyle {
        StrokeStyle(lineWidth: 1.5, lineJoin: .round, dash: dashed ? Self.dashes : [])
    }

    private func draw(_ shape: Diagram.Shape, in context: inout GraphicsContext, scale: CGFloat, letters: CGFloat) {
        let box = shape.frame.applying(.init(scaleX: scale, y: scale))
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
            case "rounded": Path(roundedRect: box, cornerRadius: min(box.width, box.height) / 6)
            case "cylinder": Path(roundedRect: box, cornerRadius: min(box.width, box.height) / 3)
            default: Path(box)
            }
        if let fill = shape.fill {
            context.fill(outline, with: .color(colour(fill)))
        }
        context.stroke(outline, with: .color(colour(shape.stroke)), style: pen(dashed: shape.isDashed))
        guard !shape.lines.isEmpty else { return }
        if shape.isGroup {
            // A group's words sit at its top left, out of the way of what
            // it holds.
            let words = context.resolve(
                Text(shape.lines.joined(separator: " ")).font(.system(size: letters)).foregroundStyle(.primary))
            let room = words.measure(in: CGSize(width: CGFloat.infinity, height: .infinity))
            let corner = CGPoint(x: box.minX + 5, y: box.minY + 3)
            context.fill(Path(CGRect(origin: corner, size: room)), with: .color(Self.paper))
            context.draw(words, at: corner, anchor: .topLeading)
        } else {
            write(
                shape.lines, around: CGPoint(x: box.midX, y: box.midY), colour: .primary, letters: letters,
                in: &context)
        }
    }

    private func draw(_ link: Diagram.Link, in context: inout GraphicsContext, scale: CGFloat, letters: CGFloat) {
        let route = link.route.map { $0.applying(.init(scaleX: scale, y: scale)) }
        guard route.count >= 2 else { return }
        let ink = colour(link.stroke)
        var line = Path()
        line.addLines(route)
        context.stroke(line, with: .color(ink), style: pen(dashed: link.isDashed))
        if link.arrow == "end" || link.arrow == "both" {
            head(at: route[route.count - 1], from: route[route.count - 2], ink: ink, in: &context)
        }
        if link.arrow == "start" || link.arrow == "both" {
            head(at: route[0], from: route[1], ink: ink, in: &context)
        }
        guard let text = link.text else { return }
        // On the middle of the line, over a patch of paper so it can be read.
        let from = route[(route.count - 1) / 2]
        let to = route[(route.count - 1) / 2 + 1]
        let middle = CGPoint(x: (from.x + to.x) / 2, y: (from.y + to.y) / 2)
        let words = context.resolve(Text(text).font(.system(size: letters)).foregroundStyle(ink))
        let room = words.measure(in: CGSize(width: CGFloat.infinity, height: .infinity))
        let patch = CGRect(
            x: middle.x - room.width / 2, y: middle.y - room.height / 2, width: room.width, height: room.height)
        context.fill(Path(patch), with: .color(Self.paper))
        context.draw(words, at: middle, anchor: .center)
    }

    /// An arrowhead at `tip`, pointing the way the line arrives from `before`.
    private func head(at tip: CGPoint, from before: CGPoint, ink: Color, in context: inout GraphicsContext) {
        let angle = atan2(tip.y - before.y, tip.x - before.x)
        let long: CGFloat = 9
        let spread: CGFloat = 0.45
        var head = Path()
        head.move(to: tip)
        head.addLine(to: CGPoint(x: tip.x - long * cos(angle - spread), y: tip.y - long * sin(angle - spread)))
        head.addLine(to: CGPoint(x: tip.x - long * cos(angle + spread), y: tip.y - long * sin(angle + spread)))
        head.closeSubpath()
        context.fill(head, with: .color(ink))
    }

    /// Lines of words, each centred, the block centred on `middle`.
    private func write(
        _ lines: [String], around middle: CGPoint, colour: Color, letters: CGFloat,
        in context: inout GraphicsContext
    ) {
        let step = letters * 1.25
        for (index, line) in lines.enumerated() {
            let words = context.resolve(Text(line).font(.system(size: letters)).foregroundStyle(colour))
            let down = (CGFloat(index) - CGFloat(lines.count - 1) / 2) * step
            context.draw(words, at: CGPoint(x: middle.x, y: middle.y + down), anchor: .center)
        }
    }
}
