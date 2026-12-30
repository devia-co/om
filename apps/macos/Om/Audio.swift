import AVFoundation
import OmCore

// The app's ends of recording and playback. Like the other adapters they
// hold no decisions. The two that touch real hardware, `EngineMicrophone`
// and `SpeakerPlayer`, cannot run in automated tests (a test machine has no
// microphone to grant), so they are checked by use; the end-to-end tests use
// the stand-ins below them (ADR 0029).

/// Listens to the microphone and hands over what it hears as 16-bit
/// samples, one channel, 48 000 a second (ADR 0012). The shared core makes
/// the recording.
@MainActor
final class EngineMicrophone: Microphone {
    private var engine: AVAudioEngine?

    func start(heard: @escaping @Sendable ([Int16]) -> Void) async throws(RecorderError) {
        // Asks the person the first time; afterwards answers at once.
        guard await AVCaptureDevice.requestAccess(for: .audio) else {
            throw .microphoneRefused
        }
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let from = input.outputFormat(forBus: 0)
        guard
            from.sampleRate > 0,
            let to = AVAudioFormat(
                commonFormat: .pcmFormatInt16, sampleRate: Double(microphoneSampleRate), channels: 1, interleaved: true),
            let converter = AVAudioConverter(from: from, to: to)
        else { throw .failed }
        input.installTap(
            onBus: 0, bufferSize: 4800, format: from, block: Self.tap(with: converter, to: to, heard: heard))
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: 0)
            throw .failed
        }
        self.engine = engine
    }

    func stop() {
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        engine = nil
    }

    /// What runs for each piece of sound, on a thread of the sound system's
    /// own. Made outside the main actor on purpose: a block made inside it
    /// would be taken to belong to the main thread, and stop the app when
    /// called from another.
    nonisolated private static func tap(
        with converter: AVAudioConverter, to format: AVAudioFormat, heard: @escaping @Sendable ([Int16]) -> Void
    ) -> AVAudioNodeTapBlock {
        { piece, _ in
            let ratio = format.sampleRate / piece.format.sampleRate
            let room = AVAudioFrameCount(Double(piece.frameLength) * ratio) + 64
            guard let converted = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: room) else { return }
            // The converter asks for input until it is told there is no
            // more for now: the piece is given once.
            nonisolated(unsafe) var given = false
            var error: NSError?
            converter.convert(to: converted, error: &error) { _, status in
                if given {
                    status.pointee = .noDataNow
                    return nil
                }
                given = true
                status.pointee = .haveData
                return piece
            }
            guard error == nil, let samples = converted.int16ChannelData else { return }
            heard(Array(UnsafeBufferPointer(start: samples[0], count: Int(converted.frameLength))))
        }
    }
}

/// "Hears" a prepared recording that ships inside the app. For end-to-end
/// tests, which cannot be given a microphone.
@MainActor
final class FixtureMicrophone: Microphone {
    func start(heard: @escaping @Sendable ([Int16]) -> Void) async throws(RecorderError) {
        guard
            let fixture = Bundle.main.url(forResource: "test-recording", withExtension: "flac"),
            let file = try? AVAudioFile(forReading: fixture),
            let sound = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)),
            (try? file.read(into: sound)) != nil,
            let samples = sound.floatChannelData
        else { throw .failed }
        // The file is read as numbers from -1 to 1; the core takes 16 bits.
        let first = UnsafeBufferPointer(start: samples[0], count: Int(sound.frameLength))
        heard(first.map { Int16(max(-1, min(1, $0)) * 32767) })
    }

    func stop() {}
}

/// Behaves as if the microphone had been refused. For end-to-end tests.
@MainActor
final class RefusedMicrophone: Microphone {
    func start(heard: @escaping @Sendable ([Int16]) -> Void) async throws(RecorderError) { throw .microphoneRefused }
    func stop() {}
}

/// Plays a recording through the Mac's sound output.
@MainActor
final class SpeakerPlayer: NSObject, Player, AVAudioPlayerDelegate {
    struct NotPlayable: Error {}

    private var player: AVAudioPlayer?
    private var whenDone: CheckedContinuation<Void, Never>?

    func play(_ audio: Data) async throws {
        stop()
        let new = try AVAudioPlayer(data: audio)
        new.delegate = self
        guard new.play() else { throw NotPlayable() }
        player = new
        await withCheckedContinuation { whenDone = $0 }
    }

    func stop() {
        player?.stop()
        player = nil
        whenDone?.resume()
        whenDone = nil
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        let finished = ObjectIdentifier(player)
        Task { @MainActor in
            // Unless something else has started playing meanwhile.
            if self.player.map(ObjectIdentifier.init) == finished {
                self.stop()
            }
        }
    }
}

/// Stands in for the speakers in end-to-end tests: takes two seconds over a
/// FLAC file and makes no sound.
@MainActor
final class SilentPlayer: Player {
    struct NotPlayable: Error {}

    private var playing: Task<Void, Never>?

    func play(_ audio: Data) async throws {
        stop()
        guard audio.starts(with: Data("fLaC".utf8)) else { throw NotPlayable() }
        let task = Task { _ = try? await Task.sleep(for: .seconds(2)) }
        playing = task
        await task.value
    }

    func stop() {
        playing?.cancel()
        playing = nil
    }
}
