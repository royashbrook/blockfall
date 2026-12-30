// ============================================================================
// Blockfall — headless checks of the sound (#360): `--audiotest`
// Everything is rendered into memory. No sound device is opened and nothing is heard.
// ============================================================================
import AVFoundation

final class AudioTests {
    private var failures = 0

    func run() -> Bool {
        memory()
        sameSound()
        print(failures == 0 ? "AUDIOTEST OK" : "AUDIOTEST FAIL: \(failures) problem(s)")
        return failures == 0
    }

    private func check(_ ok: Bool, _ what: @autoclosure () -> String) {
        if !ok { failures += 1; print("  FAIL: \(what())") }
    }

    private func wait(_ seconds: Double, until done: () -> Bool = { false }) {
        let end = Date(timeIntervalSinceNow: seconds)
        while !done(), Date() < end { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
    }

    /// Start the sound the way the game does, and see what it adds to the app at its worst.
    private func memory() {
        let before = residentFootprintMB()
        var peak = before
        let audio = GameAudio(offline: true)
        audio.start()
        let ready = { audio.trackBuffers.count >= 3 }
        wait(120) { peak = max(peak, residentFootprintMB()); return ready() }
        check(ready(), "the music was not built, \(audio.trackBuffers.count) tracks are there")
        wait(1.5) { peak = max(peak, residentFootprintMB()); return false }
        print(String(format: "audiotest: sound takes %.0f MB, %.0f MB while it builds a track, tracks %@",
                     residentFootprintMB() - before, peak - before, "\(audio.trackBuffers.keys.sorted())"))
        check(peak - before < 100, "the sound must stay under 100 MB")
        // Night falls: other tracks are wanted, and the old ones must go.
        audio.setTimeOfDay(0)
        wait(120) { peak = max(peak, residentFootprintMB()); return Set(audio.trackBuffers.keys) == [2, 3, 0] }
        check(Set(audio.trackBuffers.keys) == [2, 3, 0], "at night tracks 2, 3 and 0 are wanted, not \(audio.trackBuffers.keys.sorted())")
        check(peak - before < 100, "the sound must stay under 100 MB at night too, it took \(Int(peak - before))")
        audio.stop()
    }

    /// The mixed-down track must sound like its four voices on four players. Through the
    /// real mixers, past the point where it loops.
    private func sameSound() {
        let audio = GameAudio(offline: true), apart = GameAudio(offline: true)
        apart.voicesApart = true
        for track in [0, 7] {
            let four = apart.buildTrack(track), one = audio.buildTrack(track)
            check(four.count == 4 && one.count == 1, "track \(track) is not mixed")
            let voices = render(four), mix = render(one)
            check(voices.count == mix.count && !mix.isEmpty, "track \(track) has another length")
            let worst = zip(voices, mix).reduce(Float(0)) { max($0, abs($1.0 - $1.1)) }
            check((mix.max() ?? 0) > 0.1, "track \(track) is silent")
            check(worst < 1e-6, "track \(track) sounds different, by up to \(worst)")
            print("audiotest: track \(track), \(mix.count / 2) frames, largest difference \(worst)")
        }
    }

    private func render(_ buffers: [AVAudioPCMBuffer]) -> [Float] {
        guard let first = buffers.first, let out = AVAudioPCMBuffer(pcmFormat: first.format, frameCapacity: 4096) else { return [] }
        let engine = AVAudioEngine(), bank = AVAudioMixerNode()
        var samples: [Float] = []
        do {
            try engine.enableManualRenderingMode(.offline, format: first.format, maximumFrameCount: 4096)
            engine.attach(bank)
            engine.connect(bank, to: engine.mainMixerNode, format: first.format)
            let players = buffers.map { buffer in
                let player = AVAudioPlayerNode()
                engine.attach(player)
                engine.connect(player, to: bank, format: first.format)
                player.scheduleBuffer(buffer, at: nil, options: .loops, completionHandler: nil)
                return player
            }
            try engine.start()
            players.forEach { $0.play() }
            let total = Int(first.frameLength) + 44_100
            samples.reserveCapacity(total * 2 + 8192)
            while samples.count < total * 2, try engine.renderOffline(4096, to: out) == .success {
                for side in 0..<2 {
                    samples.append(contentsOf: UnsafeBufferPointer(start: out.floatChannelData![side], count: Int(out.frameLength)))
                }
            }
        } catch { print("  could not render: \(error)") }
        return samples
    }
}
