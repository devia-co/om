import ImageIO
import OmCore
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// The kinds of file the panel offers: the ones the server takes.
let pictureFileTypes: [UTType] = [.jpeg, .png, .heic, .webP]

/// When a photograph says it was taken, read from what the camera wrote
/// into the file. `nil` for screenshots and anything else that does not say.
func dateTaken(of picture: Data) -> Date? {
    guard
        let source = CGImageSourceCreateWithData(picture as CFData, nil),
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
        let exif = properties[kCGImagePropertyExifDictionary] as? [CFString: Any],
        let taken = exif[kCGImagePropertyExifDateTimeOriginal] as? String
    else { return nil }
    // Cameras write local time, and only sometimes how far it is from UTC.
    let offset = exif[kCGImagePropertyExifOffsetTimeOriginal] as? String
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_US_POSIX")
    format.dateFormat = offset == nil ? "yyyy:MM:dd HH:mm:ss" : "yyyy:MM:dd HH:mm:ssxxx"
    return format.date(from: taken + (offset ?? ""))
}

/// Reads the files the person chose or dropped. The sandbox lets the app
/// read each only between asking and saying it has finished.
@MainActor
func addPictures(at files: [URL], to model: AppModel) async {
    var pictures: [Data] = []
    var unreadable = false
    for file in files {
        let allowed = file.startAccessingSecurityScopedResource()
        defer { if allowed { file.stopAccessingSecurityScopedResource() } }
        if let picture = try? Data(contentsOf: file) {
            pictures.append(picture)
        } else {
            unreadable = true
        }
    }
    model.offer(pictures)
    if unreadable {
        model.pictureCouldNotBeRead()
    }
}

/// The toolbar's ways of adding pictures: from files, and from Photos.
struct AddPicturesButtons: View {
    let model: AppModel
    let addsPreparedPicture: Bool
    @State private var isChoosingFiles = false
    @State private var chosenInPhotos: [PhotosPickerItem] = []

    var body: some View {
        Button("Add Pictures", systemImage: "photo.badge.plus") {
            if addsPreparedPicture {
                // End-to-end tests: a prepared picture, no system panel.
                let picture = Bundle.main.url(forResource: "test-picture", withExtension: "png")
                    .flatMap { try? Data(contentsOf: $0) }
                model.offer([picture ?? Data()])
            } else {
                isChoosingFiles = true
            }
        }
        .accessibilityIdentifier("toolbar.addpictures")
        .fileImporter(
            isPresented: $isChoosingFiles, allowedContentTypes: pictureFileTypes, allowsMultipleSelection: true
        ) { result in
            guard case .success(let files) = result else { return }
            Task { await addPictures(at: files, to: model) }
        }
        PhotosPicker(selection: $chosenInPhotos, matching: .images, photoLibrary: .shared()) {
            Label("From Photos", systemImage: "photo.on.rectangle")
        }
        .accessibilityIdentifier("toolbar.fromphotos")
        .onChange(of: chosenInPhotos) {
            let chosen = chosenInPhotos
            guard !chosen.isEmpty else { return }
            chosenInPhotos = []
            Task {
                var pictures: [Data] = []
                var unreadable = false
                for item in chosen {
                    if let picture = try? await item.loadTransferable(type: Data.self) {
                        pictures.append(picture)
                    } else {
                        unreadable = true
                    }
                }
                model.offer(pictures)
                if unreadable {
                    model.pictureCouldNotBeRead()
                }
            }
        }
    }
}

/// The kinds of picture taken from the clipboard, the ones the app prefers
/// first. A screenshot is there as PNG; some apps copy pictures only as TIFF.
private let pastedPictureTypes: [UTType] = [.png, .jpeg, .heic, .webP, .tiff]

/// The toolbar's way of adding the picture on the clipboard, which is where
/// screenshots usually are. It is not added at once: the window shows it and
/// asks for its words first.
struct PastePictureButton: View {
    let model: AppModel
    let addsPreparedPicture: Bool

    var body: some View {
        if addsPreparedPicture {
            // End-to-end tests: a prepared picture, not the machine's clipboard.
            Button("Paste Picture", systemImage: "doc.on.clipboard") {
                model.paste(
                    Bundle.main.url(forResource: "test-picture", withExtension: "png").flatMap { try? Data(contentsOf: $0) })
            }
            .accessibilityIdentifier("toolbar.paste")
        } else {
            // The system's own paste button: it is only enabled when the
            // clipboard holds a picture, and reading through it does not make
            // macOS ask whether the app may look at the clipboard.
            PasteButton(supportedContentTypes: pastedPictureTypes) { items in
                guard let item = items.first,
                    let type = pastedPictureTypes.first(where: { item.hasItemConformingToTypeIdentifier($0.identifier) })
                else {
                    model.paste(nil)
                    return
                }
                _ = item.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, _ in
                    let picture = type == .tiff ? data.flatMap(pngPicture(fromTIFF:)) : data
                    Task { @MainActor in model.paste(picture) }
                }
            }
            .help("Paste Picture")
            .accessibilityIdentifier("toolbar.paste")
        }
    }
}

/// The same picture as a PNG file, which the server takes; it does not take TIFF.
private func pngPicture(fromTIFF picture: Data) -> Data? {
    NSBitmapImageRep(data: picture)?.representation(using: .png, properties: [:])
}

/// The pasted picture, and a place to type what it says before it is added.
struct PastedPictureSheet: View {
    let model: AppModel
    let picture: Data
    @State private var words = ""
    @State private var isAdding = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let image = NSImage(data: picture) {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 520, maxHeight: 360)
                    .frame(maxWidth: .infinity)
                    .accessibilityLabel("Picture")
                    .accessibilityIdentifier("paste.picture")
            }
            TextField("What does it say? (optional)", text: $words, axis: .vertical)
                .lineLimit(2...8)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("paste.words")
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { model.cancelPaste() }
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("paste.cancel")
                // Shown to a reader only when that is asked for.
                Button("Add and Describe") {
                    isAdding = true
                    Task { await model.addPastedPicture(words: words, described: true) }
                }
                .disabled(isAdding)
                .accessibilityIdentifier("paste.adddescribed")
                Button("Add Picture") {
                    isAdding = true
                    Task { await model.addPastedPicture(words: words, described: false) }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(isAdding)
                .accessibilityIdentifier("paste.add")
            }
        }
        .padding()
        .frame(width: 560)
    }
}

/// The picture of an entry, fetched when first shown.
struct EntryPicture: View {
    let model: AppModel
    let entry: Entry

    var body: some View {
        Group {
            if let hash = entry.blob?.hash, let data = model.pictures[hash], let image = NSImage(data: data) {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: image.size.width, maxHeight: 520, alignment: .leading)
                    .accessibilityLabel("Picture")
                    .accessibilityIdentifier("detail.picture")
            } else if let hash = entry.blob?.hash, model.pictures[hash] != nil {
                // HEIC and WebP are shown by macOS itself; this is for a
                // file that is a picture in name only.
                Text("This picture cannot be shown.")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.pictureproblem")
            } else if let hash = entry.blob?.hash, model.missingPictures.contains(hash) {
                HStack {
                    Text("The picture could not be fetched.")
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("detail.pictureproblem")
                    Button("Try Again") {
                        Task { await model.loadPicture(of: entry) }
                    }
                    .accessibilityIdentifier("detail.pictureretry")
                }
            } else {
                ProgressView()
                    .accessibilityIdentifier("detail.pictureloading")
            }
        }
        .task(id: entry.id) { await model.loadPicture(of: entry) }
    }
}

/// Pictures chosen or dropped, shown before they are added to the log,
/// which keeps everything.
struct OfferedPicturesSheet: View {
    let model: AppModel
    let pictures: [Data]
    @State private var isAdding = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(Array(pictures.enumerated()), id: \.offset) { _, picture in
                        if let image = NSImage(data: picture) {
                            Image(nsImage: image)
                                .resizable()
                                .scaledToFit()
                                .frame(maxWidth: 420, maxHeight: 320)
                                .accessibilityLabel("Picture")
                                .accessibilityIdentifier("offered.picture")
                        } else {
                            Image(systemName: "photo")
                                .font(.largeTitle)
                                .frame(width: 160, height: 160)
                                .accessibilityIdentifier("offered.unreadable")
                        }
                    }
                }
            }
            HStack {
                Spacer()
                Button("Discard", role: .cancel) { model.discardOffered() }
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("offered.discard")
                // Shown to a reader only when that is asked for.
                Button("Add and Describe") {
                    isAdding = true
                    Task { await model.addOffered(described: true) }
                }
                .disabled(isAdding)
                .accessibilityIdentifier("offered.adddescribed")
                Button(pictures.count == 1 ? "Add Picture" : "Add Pictures") {
                    isAdding = true
                    Task { await model.addOffered(described: false) }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(isAdding)
                .accessibilityIdentifier("offered.add")
            }
        }
        .padding()
        .frame(width: 560)
    }
}
