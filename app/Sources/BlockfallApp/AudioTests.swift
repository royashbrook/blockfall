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
        otherDevice()
        noDeviceWhenTheTrackShouldChange()
        wakingAVillage()
        howLoudItCanGet()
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

    /// Headphones come or go while the music plays: the engine stops, says so, and must play on.
    private func otherDevice() {
        let audio = GameAudio(offline: true)
        audio.start()
        guard let engine = audio.engine else { check(false, "no sound engine"); return }
        /// The loudest sample while it plays on for a while.
        func loudness(_ seconds: Double) -> Float {
            guard let out = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 4096) else { return 0 }
            var peak: Float = 0
            wait(seconds) {
                if engine.isRunning, (try? engine.renderOffline(4096, to: out)) == .success {
                    for i in 0..<Int(out.frameLength) { peak = max(peak, abs(out.floatChannelData![0][i])) }
                }
                return false
            }
            return peak
        }
        func change() {
            engine.stop()   // the system does this, and then tells the app
            NotificationCenter.default.post(name: .AVAudioEngineConfigurationChange, object: engine)
        }
        wait(120) { audio.trackBuffers[0] != nil }
        check(loudness(3) > 0.005, "the music must play before the change")
        change()
        check(loudness(3) > 0.005, "the music must play on after the change")
        check(engine.isRunning, "the engine must run again")
        audio.stop()
        change()
        wait(0.5)
        check(!engine.isRunning, "sound that was switched off must stay off")
        print("audiotest: a new sound device")
    }

    /// The time for the next track comes while there is no output at all. The music must still
    /// go on to other tracks once there is one again.
    private func noDeviceWhenTheTrackShouldChange() {
        let audio = GameAudio(offline: true)
        audio.trackSeconds = 1.5
        audio.start()
        guard let engine = audio.engine else { check(false, "no sound engine"); return }
        wait(120) { audio.trackBuffers[1] != nil }
        let first = audio.currentTrackIndex
        engine.stop()
        wait(3)
        check(audio.currentTrackIndex == first, "the track changed with nothing to play it on")
        NotificationCenter.default.post(name: .AVAudioEngineConfigurationChange, object: engine)
        wait(6) { audio.currentTrackIndex != first }
        check(audio.currentTrackIndex != first, "the music never goes on to another track")
        audio.stop()
        print("audiotest: no device when the track should change")
    }

    /// #364 a note for each of seven torches, each higher than the last, and a tune with the 8th.
    private func wakingAVillage() {
        let tunes = GameAudio(offline: true).makeWakeTunes()
        check(tunes.count == 9, "seven notes, a tune and a short one, not \(tunes.count)")
        guard tunes.count == 9 else { return }
        var pitch: [Int] = []
        for (i, tune) in tunes.enumerated() {
            guard let samples = tune.floatChannelData?[0] else { continue }
            let n = Int(tune.frameLength)
            var loudest: Float = 0, crossings = 0
            for k in 0..<n { loudest = max(loudest, abs(samples[k])) }
            for k in 1..<min(n, 13_000) where samples[k - 1] < 0 && samples[k] >= 0 { crossings += 1 }
            check(loudest > 0.1 && loudest <= 0.91, "tune \(i + 1) is too quiet or too loud: \(loudest)")
            if i < 7 { pitch.append(crossings) }
        }
        check(pitch == pitch.sorted() && Set(pitch).count == 7, "every note must be higher: \(pitch)")
        let seconds = Double(tunes[7].frameLength) / 44_100
        check(seconds > 3 && seconds < 8, "the tune takes \(seconds) seconds")
        let short = Double(tunes[8].frameLength) / 44_100
        check(short > 0.6 && short < 1.6, "the short one takes \(short) seconds")
        print("audiotest: waking a village, \(seconds) seconds of music")
    }

    /// #368: a thousand things at once, with wild numbers, are no louder than a tree that falls in
    /// the normal game. The engine lets 12 sounds a second through then (calm.rs), and there are
    /// only so many players here.
    private func howLoudItCanGet() {
        let audio = GameAudio(offline: true)
        audio.setMusicEnabled(false)
        audio.setAmbienceEnabled(false)
        audio.start()
        guard let engine = audio.engine, let out = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 735) else { check(false, "no sound engine"); return }
        wait(120) { audio.trackBuffers.count >= 1 }
        /// The loudest sample, and the loudest second as a whole, in some frames of a 60th second.
        func listen(_ frames: Int, _ play: (Int) -> Void) -> (peak: Float, second: Float) {
            var peak: Float = 0, sums: [Float] = []
            for i in 0..<frames {
                play(i)
                guard (try? engine.renderOffline(735, to: out)) == .success else { continue }
                var sum: Float = 0
                for k in 0..<Int(out.frameLength) { let v = abs(out.floatChannelData![0][k]); peak = max(peak, v); sum += v * v }
                sums.append(sum)
            }
            let seconds = stride(from: 0, to: max(1, sums.count - 59), by: 1).map { sums[$0..<min($0 + 60, sums.count)].reduce(0, +) }
            return (peak, (seconds.max() ?? 0).squareRoot())
        }
        let kinds: [GameAudio.Sfx] = [.hurt, .mine, .pickup, .place, .jump]
        // Six leaves, the logs landing, a hit and a step: felling a tree beside a fight.
        let normal = listen(300) { i in
            if i % 60 == 0 { (0..<6).forEach { _ in audio.playBreak(materialClass: 6) }; audio.playBreak(materialClass: 2) }
            if i % 60 < 12 { audio.play(.pickup) }
            if i % 27 == 0 { audio.playStep(1); audio.play(.mine) }
        }
        _ = listen(120) { _ in }
        let wild = listen(300) { i in if i % 5 == 0 { audio.play(kinds[i / 5 % kinds.count]) } }
        audio.stop()
        print(String(format: "audiotest: the loudest sample %.2f with wild numbers, %.2f normally; the loudest second %.1f and %.1f",
                     wild.peak, normal.peak, wild.second, normal.second))
        check(normal.peak > 0.05, "control: there is something to hear")
        check(wild.peak <= normal.peak * 1.02 && wild.second <= normal.second * 1.02, "wild numbers are louder than the normal game")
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
