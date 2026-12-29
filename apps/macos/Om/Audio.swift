import AVFoundation
import OmCore

// The app's ends of recording and playback. Like the other adapters they
// hold no decisions. The two that touch real hardware, `MicrophoneRecorder`
// and `SpeakerPlayer`, cannot run in automated tests (a test machine has no
// microphone to grant), so they are checked by use; the end-to-end tests use
// the stand-ins below them (ADR 0029).

/// Records the microphone to a FLAC file, one channel (ADR 0012).
@MainActor
final class MicrophoneRecorder: Recorder {
    private var recorder: AVAudioRecorder?

    func start() async throws(RecorderError) {
        // Asks the person the first time; afterwards answers at once.
        guard await AVCaptureDevice.requestAccess(for: .audio) else {
            throw .microphoneRefused
        }
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatFLAC,
            AVSampleRateKey: 48_000,
            AVNumberOfChannelsKey: 1,
            AVEncoderBitDepthHintKey: 16,
        ]
        guard let new = try? AVAudioRecorder(url: file, settings: settings) else {
            throw .failed
        }
        new.isMeteringEnabled = true
        guard new.record() else {
            new.deleteRecording()
            throw .failed
        }
        recorder = new
    }

    func stop() async throws(RecorderError) -> URL {
        guard let recorder else { throw .failed }
        // Closes the file, which is then complete.
        recorder.stop()
        self.recorder = nil
        return recorder.url
    }

    func cancel() {
        recorder?.stop()
        recorder?.deleteRecording()
        recorder = nil
    }

    var level: Double {
        guard let recorder else { return 0 }
        recorder.updateMeters()
        // Decibels, where 0 is the loudest; anything under -50 shows as silence.
        let decibels = Double(recorder.averagePower(forChannel: 0))
        return min(1, max(0, (decibels + 50) / 50))
    }
}

/// "Records" a prepared file that ships inside the app. For end-to-end tests.
@MainActor
final class FixtureRecorder: Recorder {
    let level = 0.5

    func start() async throws(RecorderError) {}

    func stop() async throws(RecorderError) -> URL {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")
        guard
            let fixture = Bundle.main.url(forResource: "test-recording", withExtension: "flac"),
            (try? FileManager.default.copyItem(at: fixture, to: file)) != nil
        else { throw .failed }
        return file
    }

    func cancel() {}
}

/// Behaves as if the microphone had been refused. For end-to-end tests.
@MainActor
final class RefusedRecorder: Recorder {
    let level = 0.0

    func start() async throws(RecorderError) { throw .microphoneRefused }
    func stop() async throws(RecorderError) -> URL { throw .failed }
    func cancel() {}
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
