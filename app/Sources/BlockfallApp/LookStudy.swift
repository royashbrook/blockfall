// ============================================================================
// Blockfall - LookStudy (#362)
// Headless pictures of the same places in today's look and in each look under study.
//
//   Blockfall --looks <folder>          every view: one picture per look, one sheet per view
//   BF_LOOK_VIEW=village,forest,grey    only these views
//   BF_LOOK_LIST=0,1,2,3                only these looks (0 is today)
//   BF_LOOK_BENCH=<rounds>              also time each look on the very same frame, once the load is below 20
//
// One world, one engine frame, one camera and one time of day are drawn once per look, so
// nothing but the look can differ between the pictures. The passes, their order, the 1280
// wide scene and the MetalFX step up to 2560x1600 are the ones Renderer.draw uses. Not
// drawn: the hand, the HUD, and the birds and pollen (they are the renderer's own state).
// ============================================================================
import AppKit
import CBlockcore
import MetalFX
import MetalKit
import simd

private struct LookView {
    var name: String
    var title: String
    var seed: UInt64
    var pose: [Float]        // x, y, z, yaw, pitch
    var timeOfDay: Float     // engine phase: 0.25 is noon, about 0.53 is sunset
    var awake: Bool          // draw the region in full colour, as after waking the village
    var cover: Float         // cloud cover
}

private let lookViews: [LookView] = [
    LookView(name: "village", title: "A village by day", seed: 16,
             pose: [-1096.8, 13.5, 1115.8, 5.498, -0.08], timeOfDay: 0.36, awake: true, cover: 0.45),
    LookView(name: "forest", title: "A forest at sunset", seed: 24,
             pose: [934.5, 10.0, -383.5, 2.450, -0.06], timeOfDay: 0.525, awake: true, cover: 0.45),
    LookView(name: "grey", title: "The grey village", seed: 10,
             pose: [92.9, 12.5, -111.9, 5.498, -0.08], timeOfDay: 0.36, awake: false, cover: 0.45),
    LookView(name: "horizon", title: "Extra: far away, from high up", seed: 24,
             pose: [980, 38, -330, 2.0, -0.10], timeOfDay: 0.36, awake: true, cover: 0.45),
    LookView(name: "night", title: "Extra: the village at night", seed: 16,
             pose: [-1096.8, 13.5, 1115.8, 5.498, 0.02], timeOfDay: 0.68, awake: true, cover: 0.45),
]

/// Everything of the live renderer that a look can change.
private struct LookPipes {
    let sky, terrain, water, prop, bright, blurH, blurV, composite: MTLRenderPipelineState
    let entities: EntityRenderer

    init?(_ device: MTLDevice, look: Int) {
        let lib: MTLLibrary
        do { lib = try device.makeLibrary(source: Renderer.shaderSource, options: Renderer.lookOptions(look)) }
        catch { print("FAIL: look \(look) does not compile: \(error)"); return nil }
        func pipe(_ v: String, _ f: String, _ format: MTLPixelFormat = .rgba16Float,
                  depth: Bool, blend: Bool = false) -> MTLRenderPipelineState? {
            let d = MTLRenderPipelineDescriptor()
            d.vertexFunction = lib.makeFunction(name: v)
            d.fragmentFunction = lib.makeFunction(name: f)
            d.colorAttachments[0].pixelFormat = format
            if depth { d.depthAttachmentPixelFormat = .depth32Float }
            if blend {
                d.colorAttachments[0].isBlendingEnabled = true
                d.colorAttachments[0].sourceRGBBlendFactor = .sourceAlpha
                d.colorAttachments[0].destinationRGBBlendFactor = .oneMinusSourceAlpha
                d.colorAttachments[0].sourceAlphaBlendFactor = .one
                d.colorAttachments[0].destinationAlphaBlendFactor = .zero
            }
            do { return try device.makeRenderPipelineState(descriptor: d) }
            catch { print("FAIL: look \(look) \(f): \(error)"); return nil }
        }
        guard let sky = pipe("skyVmain", "skyFmain", depth: true),
              let terrain = pipe("vmain", "fmain", depth: true),
              let water = pipe("vmain", "waterFmain", depth: true, blend: true),
              let prop = pipe("propInstVmain", "propFmain", depth: true),
              let bright = pipe("fullscreenVert", "bloomBrightFrag", depth: false),
              let blurH = pipe("fullscreenVert", "bloomBlurHFrag", depth: false),
              let blurV = pipe("fullscreenVert", "bloomBlurVFrag", depth: false),
              let composite = pipe("fullscreenVert", "compositeFrag", .bgra8Unorm, depth: false)
        else { return nil }
        self.sky = sky; self.terrain = terrain; self.water = water; self.prop = prop
        self.bright = bright; self.blurH = blurH; self.blurV = blurV; self.composite = composite
        entities = EntityRenderer(device: device, colorFormat: .rgba16Float, look: look)
    }
}

private func loadAverage() -> Double {
    var l = [Double](repeating: 0, count: 1)
    return getloadavg(&l, 1) == 1 ? l[0] : -1
}

func runLookStudy(folder: String) -> Bool {
    let env = ProcessInfo.processInfo.environment
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    let looks = (env["BF_LOOK_LIST"] ?? "0,1,2,3").split(separator: ",").compactMap { Int($0) }
        .filter { $0 >= 0 && $0 < Renderer.lookNames.count }
    let wanted = env["BF_LOOK_VIEW"]?.split(separator: ",").map(String.init)
    var views = lookViews.filter { wanted == nil || wanted!.contains($0.name) }
    // Scouting: BF_LOOK_POSES="name:x,y,z,yaw,pitch;..." borrows the rest from the first view.
    if let spec = env["BF_LOOK_POSES"], let base = views.first {
        views = spec.split(separator: ";").compactMap { item in
            let p = item.split(separator: ":")
            guard p.count == 2 else { return nil }
            let v = p[1].split(separator: ",").compactMap { Float($0) }
            guard v.count == 5 else { return nil }
            var view = base
            view.name = String(p[0]); view.pose = v
            view.seed = UInt64(env["BF_SHOT_SEED"] ?? "") ?? base.seed
            view.timeOfDay = Float(env["BF_SHOT_TOD"] ?? "") ?? base.timeOfDay
            view.awake = env["BF_LOOK_AWAKE"].map { $0 == "1" } ?? base.awake
            return view
        }
    }
    guard !views.isEmpty, !looks.isEmpty else { print("FAIL: no such view or look"); return false }
    try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)

    var pipes: [Int: LookPipes] = [:]
    for look in looks {
        guard let p = LookPipes(device, look: look) else { return false }
        pipes[look] = p
    }
    var seeds: [UInt64] = []
    for v in views where !seeds.contains(v.seed) { seeds.append(v.seed) }
    for seed in seeds {
        guard drawLooks(device, seed: seed, views: views.filter { $0.seed == seed }, looks: looks,
                        pipes: pipes, folder: folder, env: env) else { return false }
    }
    return true
}

private func drawLooks(_ device: MTLDevice, seed: UInt64, views: [LookView], looks: [Int],
                       pipes: [Int: LookPipes], folder: String, env: [String: String]) -> Bool {
    let queue = device.makeCommandQueue()!
    let registry = BufferRegistry(device: device)

    // ---- the world: a new one in a folder of its own, never a player's -------
    let saves = env["BF_LOOK_SAVES"] ?? NSTemporaryDirectory()
    let save = (saves as NSString).appendingPathComponent("bf_looks_\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(atPath: save) }
    var cfg = bf_engine_config()
    cfg.abi_version = BF_ABI_VERSION; cfg.role = BF_ROLE_SINGLEPLAYER; cfg.start_mode = BF_MODE_CREATIVE
    cfg.render_distance_chunks = 24
    let content = [(Bundle.main.resourcePath ?? ".") + "/content", "content"]
        .first { FileManager.default.fileExists(atPath: $0 + "/blocks") }
    guard let content else { print("FAIL: run this from the repository, or from the built app"); return false }
    cfg.content_dir = persistentCString(content)
    cfg.save_dir = persistentCString(save)
    cfg.player_name = persistentCString("look")
    var err = BF_OK
    guard let e = bf_engine_create(&cfg, &err), err == BF_OK else { print("FAIL: engine"); return false }
    defer { bf_engine_destroy(e) }
    harnessForgetShadowVolume()
    var alloc = bf_gpu_allocator()
    alloc.user = Unmanaged.passUnretained(registry).toOpaque()
    alloc.alloc = allocTrampoline; alloc.free_ = freeTrampoline
    _ = bf_set_gpu_allocator(e, &alloc)
    guard bf_world_new(e, seed) == BF_OK else { print("FAIL: world"); return false }
    bf_set_difficulty(e, 0)

    // ---- targets: a 1280 wide scene stepped up to 2560, as on an M1 Air -------
    let scale = Int(env["BF_LOOK_SCALE"] ?? "") ?? 1       // 2 draws the scene itself at 2560 wide
    let W = 1280 * scale, H = 800 * scale, outW = 2560, outH = 1600
    func tex(_ f: MTLPixelFormat, _ w: Int, _ h: Int, _ usage: MTLTextureUsage,
             shared: Bool = false) -> MTLTexture {
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: f, width: w, height: h, mipmapped: false)
        d.usage = usage; d.storageMode = shared ? .shared : .private
        return device.makeTexture(descriptor: d)!
    }
    let hdr = tex(.rgba16Float, W, H, [.renderTarget, .shaderRead])
    let depth = tex(.depth32Float, W, H, [.renderTarget, .shaderRead])
    let bloomA = tex(.rgba16Float, W / 2, H / 2, [.renderTarget, .shaderRead])
    let bloomB = tex(.rgba16Float, W / 2, H / 2, [.renderTarget, .shaderRead])
    let noRays = tex(.rgba16Float, 1, 1, [.renderTarget, .shaderRead])
    let sd = MTLFXSpatialScalerDescriptor()
    sd.inputWidth = W; sd.inputHeight = H; sd.outputWidth = outW; sd.outputHeight = outH
    sd.colorTextureFormat = .bgra8Unorm; sd.outputTextureFormat = .bgra8Unorm
    sd.colorProcessingMode = .perceptual
    guard let scaler = sd.makeSpatialScaler(device: device) else { print("FAIL: no MetalFX here"); return false }
    let low = tex(.bgra8Unorm, W, H, scaler.colorTextureUsage.union(.renderTarget))
    let up = tex(.bgra8Unorm, outW, outH, scaler.outputTextureUsage)
    var results: [Int: MTLTexture] = [:]
    for look in looks { results[look] = tex(.bgra8Unorm, outW, outH, [.shaderRead], shared: true) }

    func depthState(_ f: MTLCompareFunction, write: Bool) -> MTLDepthStencilState {
        let d = MTLDepthStencilDescriptor(); d.depthCompareFunction = f; d.isDepthWriteEnabled = write
        return device.makeDepthStencilState(descriptor: d)!
    }
    let solid = depthState(.less, write: true), none = depthState(.always, write: false)
    let blended = depthState(.lessEqual, write: false)
    let propModels = Renderer.makePropModelTable(device: device)

    var tick = 0
    var last = CACurrentMediaTime()
    /// One engine step with the camera held where the view wants it.
    func step(_ view: LookView, _ use: (inout bf_render_frame) -> Void) {
        tick += 1; registry.currentFrame = tick; registry.collect()
        let now = CACurrentMediaTime(); let dt = min(0.05, now - last); last = now
        var input = bf_frame_input()
        bf_debug_set_camera(e, view.pose[0], view.pose[1], view.pose[2], view.pose[3], view.pose[4])
        _ = bf_frame_begin(e, &input, dt)
        bf_debug_set_camera(e, view.pose[0], view.pose[1], view.pose[2], view.pose[3], view.pose[4])
        var f = bf_render_frame()
        _ = bf_frame_acquire_render(e, &f)
        use(&f)
        bf_frame_end(e)
        registry.markFrameCompleted(tick); registry.collect()
    }

    for view in views {
        // Let the land, its light and its people arrive.
        let start = CACurrentMediaTime()
        let least = Double(env["BF_LOOK_SETTLE"] ?? "") ?? 40
        var active: Int32 = 0, target: Int32 = 0, backlog: UInt32 = .max
        repeat {
            step(view) { _ in }
            _ = bf_debug_stream_status(e, &active, &target, &backlog)
            usleep(3000)
        } while CACurrentMediaTime() - start < least
            || ((active != target || backlog > 16) && CACurrentMediaTime() - start < 300)
        guard active == target, backlog <= 16 else {
            print("FAIL: \(view.name) never finished loading (\(active) of \(target), \(backlog) left)")
            return false
        }

        var ok = true
        step(view) { f in
            f.camera.time_of_day = view.timeOfDay
            let a = view.timeOfDay * 6.2831853
            f.camera.sun_dir = bf_vec3(x: cos(a) * 0.6, y: -sin(a) - 0.25, z: 0.90)
            var roles = bf_entity_role_action_view()
            _ = bf_entity_role_actions(e, &roles)
            var faces = bf_entity_appearance_view()
            _ = bf_entity_appearances(e, &faces)
            guard let shadow = harnessUploadShadowVolume(device, e) else {
                print("FAIL: no shadow grid"); ok = false; return
            }
            let awake = view.awake
            var people = Array(UnsafeBufferPointer(start: f.entities, count: Int(f.entity_count)))
            if awake { for i in people.indices { people[i].sat = 1 } }
            let props = PropBatch(device, f, awake: awake)
            let bufs = registry.snapshot()
            print("\(view.name): \(f.draw_count) chunks, \(f.prop_instance_count) props, "
                + "\(people.count) people and animals, region colour \(f.camera.local_sat)")

            // ---- the live frame (Renderer.draw), once with these pipelines -------
            let sun = f.camera.sun_dir, tod = f.camera.time_of_day
            let fovy: Float = 1.20, aspect = Float(outW) / Float(outH)
            let proj = Renderer.perspective(fovy: fovy, aspect: aspect, near: 0.05, far: 512)
            let viewM = Renderer.mat(f.camera.view), viewProj = proj * viewM
            let rel = Renderer.cameraRelativeViewProj(projection: proj, view: viewM)
            let cam = SIMD4<Float>(f.camera.position.x, f.camera.position.y, f.camera.position.z, 1)
            let right = SIMD3(viewM.columns.0.x, viewM.columns.1.x, viewM.columns.2.x)
            let upV = SIMD3(viewM.columns.0.y, viewM.columns.1.y, viewM.columns.2.y)
            let fwd = SIMD3(-viewM.columns.0.z, -viewM.columns.1.z, -viewM.columns.2.z)
            let clock: Float = 20
            let sunTime = SIMD4<Float>(sun.x, sun.y, sun.z, tod)
            let weather = Renderer.packWeather(precip: 0, cover: Renderer.cloudCoverOverride ?? view.cover)
            let dayT = Renderer.dayLight(tod)
            let flare = Renderer.sunFlareGate(viewProj: viewProj, camPos: SIMD3(cam.x, cam.y, cam.z),
                                              sunDir: SIMD3(sun.x, sun.y, sun.z), dayT: dayT)

            func encode(_ p: LookPipes, look: Int, into out: MTLTexture?, wait: Bool = true) -> MTLCommandBuffer {
                let cmd = queue.makeCommandBuffer()!
                let rp = MTLRenderPassDescriptor()
                rp.colorAttachments[0].texture = hdr
                rp.colorAttachments[0].loadAction = .clear; rp.colorAttachments[0].storeAction = .store
                rp.depthAttachment.texture = depth
                rp.depthAttachment.loadAction = .clear; rp.depthAttachment.storeAction = .store
                rp.depthAttachment.clearDepth = 1
                let enc = cmd.makeRenderCommandEncoder(descriptor: rp)!
                func sky(_ depth: MTLDepthStencilState) {
                enc.setRenderPipelineState(p.sky); enc.setDepthStencilState(depth); enc.setCullMode(.none)
                var su = SkyUniforms(sunDirTime: sunTime,
                                     camRight: SIMD4(right, tan(fovy * 0.5)), camUp: SIMD4(upV, aspect),
                                     camFwd: SIMD4(fwd, 0))
                enc.setVertexBytes(&su, length: MemoryLayout<SkyUniforms>.stride, index: 0)
                enc.setFragmentBytes(&su, length: MemoryLayout<SkyUniforms>.stride, index: 0)
                var wuSky = WaterUniforms(wallClockSecs: clock, underwater: 0, cameraPosW: cam)
                wuSky.weatherPack = weather
                enc.setFragmentBytes(&wuSky, length: MemoryLayout<WaterUniforms>.stride, index: 1)
                enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
                }
                if look == 0 { sky(none) }

                var wu = WaterUniforms(wallClockSecs: clock, underwater: 0, cameraPosW: cam, sunDirTime: sunTime)
                wu.voxOrigin = shadow.voxOrigin; wu.voxDims = shadow.voxDims; wu.weatherPack = weather
                var wind = WindUniforms(wallClockSecs: clock, rainStrength: 0)
                wind.camPosH = cam
                func land(waterOnly: Bool) {
                    enc.setFragmentBytes(&wu, length: MemoryLayout<WaterUniforms>.stride, index: 2)
                    enc.setFragmentTexture(shadow.tex, index: 0); enc.setFragmentTexture(shadow.coarse, index: 1)
                    enc.setFragmentBytes(&wind, length: MemoryLayout<WindUniforms>.stride, index: 3)
                    enc.setVertexBytes(&wind, length: MemoryLayout<WindUniforms>.stride, index: 3)
                    for i in 0..<Int(f.draw_count) {
                        let d = f.draws[i]
                        if waterOnly && d.material_id & 2 == 0 { continue }
                        guard d.index_count > 0, let vb = bufs[d.vertex_buffer], let ib = bufs[d.index_buffer]
                        else { continue }
                        var u = Uniforms(
                            viewProj: rel,
                            chunkOrigin: SIMD4(Float(d.chunk_origin.x), Float(d.chunk_origin.y),
                                               Float(d.chunk_origin.z), awake ? 1 : d.dim_saturation),
                            sunDirTime: sunTime, lightViewProj: matrix_identity_float4x4,
                            dimSatN: SIMD4(awake ? 1 : d.dim_sat_px, awake ? 1 : d.dim_sat_pz,
                                           awake ? 1 : d.dim_sat_pxz, Float(d.material_id & 1)))
                        enc.setVertexBuffer(vb, offset: Int(d.vertex_offset), index: 0)
                        enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                        enc.drawIndexedPrimitives(type: .triangle, indexCount: Int(d.index_count),
                                                  indexType: .uint32, indexBuffer: ib,
                                                  indexBufferOffset: Int(d.index_offset))
                    }
                }
                enc.setRenderPipelineState(p.terrain); enc.setDepthStencilState(solid)
                enc.setCullMode(.back); enc.setFrontFacing(.counterClockwise)
                land(waterOnly: false)

                enc.setRenderPipelineState(p.prop); enc.setCullMode(.none)
                enc.setVertexBuffer(propModels, offset: 0, index: 2)
                props.draw(enc, look: look, PropUniforms(viewProj: rel, params: SIMD4(0.30 + 0.70 * dayT, clock, 0, 0),
                                             camPosH: cam))

                enc.setRenderPipelineState(p.terrain)
                let es = EntityShadowUniforms(sunDirTime: sunTime, voxOrigin: shadow.voxOrigin,
                                              voxDims: shadow.voxDims, params: SIMD4(1, 0, 0, 0))
                people.withUnsafeBufferPointer {
                    p.entities.encode(enc, viewProj: viewProj, entities: $0.baseAddress, count: people.count,
                                      shadow: es, occ: shadow.tex, occCoarse: shadow.coarse, camPosH: cam,
                                      animationTime: clock,
                                      roleActions: roles.entries, roleActionCount: Int(roles.count),
                                      appearances: faces.entries, appearanceCount: Int(faces.count))
                }
                if look > 0 { sky(blended) }
                enc.setRenderPipelineState(p.water); enc.setDepthStencilState(blended); enc.setCullMode(.none)
                land(waterOnly: true)
                enc.endEncoding()

                func full(_ pipe: MTLRenderPipelineState, _ from: MTLTexture, _ to: MTLTexture,
                          _ extra: (MTLRenderCommandEncoder) -> Void = { _ in }) {
                    let rp = MTLRenderPassDescriptor()
                    rp.colorAttachments[0].texture = to
                    rp.colorAttachments[0].loadAction = .dontCare; rp.colorAttachments[0].storeAction = .store
                    let enc = cmd.makeRenderCommandEncoder(descriptor: rp)!
                    enc.setRenderPipelineState(pipe); enc.setFragmentTexture(from, index: 0); extra(enc)
                    enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3); enc.endEncoding()
                }
                full(p.bright, hdr, bloomA); full(p.blurH, bloomA, bloomB); full(p.blurV, bloomB, bloomA)
                full(p.composite, hdr, low) { enc in
                    var pu = PostUniforms(bloomStrength: 0.08, vignetteStr: 0.22, satBoost: 1.18, rainStrength: 0,
                                          wallClockSecs: clock, sunScreenX: flare.uv.x, sunScreenY: flare.uv.y,
                                          sunColorR: 1, sunColorG: 0.6 + 0.35 * dayT, sunColorB: 0.3 + 0.5 * dayT,
                                          greyHaze: awake ? 0 : max(0, 1 - f.camera.local_sat))
                    pu.lensFlareStr = flare.strength
                    var vu = VolUniforms(invViewProj: viewProj.inverse)
                    enc.setFragmentTexture(bloomA, index: 1); enc.setFragmentTexture(depth, index: 2)
                    enc.setFragmentTexture(noRays, index: 5)
                    enc.setFragmentBytes(&pu, length: MemoryLayout<PostUniforms>.stride, index: 0)
                    enc.setFragmentBytes(&vu, length: MemoryLayout<VolUniforms>.stride, index: 1)
                }
                scaler.colorTexture = low; scaler.outputTexture = up
                scaler.inputContentWidth = W; scaler.inputContentHeight = H
                scaler.encode(commandBuffer: cmd)
                if let out, let blit = cmd.makeBlitCommandEncoder() {
                    blit.copy(from: up, to: out); blit.endEncoding()
                }
                cmd.commit()
                guard wait else { return cmd }
                cmd.waitUntilCompleted()
                if let error = cmd.error { print("FAIL: GPU: \(error)"); ok = false }
                return cmd
            }

            for look in looks { _ = encode(pipes[look]!, look: look, into: results[look]) }

            // ---- timing: the same frame again and again, the looks taking turns -----
            if let rounds = Int(env["BF_LOOK_BENCH"] ?? ""), rounds > 0 {
                var ms: [Int: [Double]] = [:]
                // A busy Mac times the other work too, so wait for a quiet one.
                let asked = CACurrentMediaTime()
                while loadAverage() >= 20 && CACurrentMediaTime() - asked < 1200 { sleep(5) }
                let before = loadAverage()
                guard before < 20 else { print("FAIL: too busy to time, load \(before)"); ok = false; return }
                // Ten frames queued one behind the other keep the GPU awake and at full speed. One
                // frame at a time would mostly measure how it dozes off in between.
                for r in 0..<(rounds + 2) {
                    for i in looks.indices {
                        let look = looks[(i + r) % looks.count]
                        let run = (0..<10).map { _ in encode(pipes[look]!, look: look, into: nil, wait: false) }
                        run.forEach { $0.waitUntilCompleted() }
                        if r >= 2 {
                            ms[look, default: []].append((run[9].gpuEndTime - run[1].gpuEndTime) * 1000 / 8)
                        }
                    }
                }
                let base = (ms[looks[0]] ?? [1]).sorted()[rounds / 2]
                for look in looks {
                    let s = ms[look]!.sorted()
                    print(String(format: "LOOKTIME %@ look %d scene %dx%d: gpu median %.2f ms, slowest tenth from %.2f ms, x%.2f of look %d (%d runs of ten frames, load %.1f to %.1f)",
                                 view.name, look, W, H, s[s.count / 2], s[s.count * 9 / 10], s[s.count / 2] / base,
                                 looks[0], s.count, before, loadAverage()))
                }
            }
        }
        guard ok else { return false }

        var images: [(Int, CGImage)] = []
        for look in looks {
            guard let img = cgImageFromTexture(results[look]!) else { print("FAIL: picture"); return false }
            let path = "\(folder)/\(view.name)-\(look)-\(Renderer.lookSlug(look)).png"
            guard writeCGImagePNG(img, to: path) else { print("FAIL: \(path)"); return false }
            print("wrote \(path)")
            images.append((look, img))
        }
        if looks.count > 1 {
            let path = "\(folder)/sheet-\(view.name).png"
            guard let sheet = lookSheet(view.title, images), writeCGImagePNG(sheet, to: path) else {
                print("FAIL: \(path)"); return false
            }
            print("wrote \(path)")
        }
    }
    return true
}

/// The props of one frame, sorted by kind once and drawn as Renderer.draw does.
private struct PropBatch {
    var buffer: MTLBuffer?
    var rows: [(row: Int, offset: Int, count: Int)] = []

    init(_ device: MTLDevice, _ f: bf_render_frame, awake: Bool) {
        var buckets = Array(repeating: [bf_prop_instance](), count: Renderer.propRowCount)
        for i in 0..<Int(f.prop_instance_count) {
            var p = f.prop_instances[i]
            if awake { p.sat = 1 }
            let row = Renderer.propRow(for: p.type)
            if row >= 0 { buckets[row].append(p) }
        }
        let all = buckets.flatMap { $0 }
        guard !all.isEmpty else { return }
        let stride = MemoryLayout<bf_prop_instance>.stride
        buffer = device.makeBuffer(bytes: all, length: all.count * stride, options: .storageModeShared)
        var at = 0
        for (row, b) in buckets.enumerated() where !b.isEmpty {
            rows.append((row, at * stride, b.count)); at += b.count
        }
    }

    func draw(_ enc: MTLRenderCommandEncoder, look: Int, _ base: PropUniforms) {
        guard let buffer else { return }
        for r in rows {
            var u = base
            u.params.w = Float(Renderer.propRowVertsPerShape[r.row])
            if look > 0 { enc.setCullMode(Renderer.propCullMode(r.row)) }
            enc.setVertexBuffer(buffer, offset: r.offset, index: 0)
            enc.setVertexBytes(&u, length: MemoryLayout<PropUniforms>.stride, index: 1)
            enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: Renderer.propRowVertexCounts[r.row],
                               instanceCount: r.count)
        }
    }
}

/// The looks side by side with their names, today last.
private func lookSheet(_ title: String, _ images: [(Int, CGImage)]) -> CGImage? {
    let cols = images.filter { $0.0 != 0 } + images.filter { $0.0 == 0 }
    let w = 1280, h = 800, gap = 16, top = 110
    let W = cols.count * w + (cols.count + 1) * gap, H = top + h + gap
    guard let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0,
                              space: CGColorSpace(name: CGColorSpace.sRGB)!,
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    ctx.setFillColor(CGColor(red: 0.13, green: 0.14, blue: 0.17, alpha: 1))
    ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))
    ctx.interpolationQuality = .high
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
    for (i, item) in cols.enumerated() {
        let x = gap + i * (w + gap)
        ctx.draw(item.1, in: CGRect(x: x, y: gap, width: w, height: h))
        func text(_ s: String, _ size: CGFloat, _ weight: NSFont.Weight, _ grey: CGFloat, _ y: CGFloat) {
            (s as NSString).draw(at: NSPoint(x: CGFloat(x) + 4, y: CGFloat(gap + h) + y),
                                 withAttributes: [.font: NSFont.systemFont(ofSize: size, weight: weight),
                                                  .foregroundColor: NSColor(white: grey, alpha: 1)])
        }
        text(Renderer.lookNames[item.0].name, 42, .bold, 1, 46)
        text(i == 0 ? "\(Renderer.lookNames[item.0].line)  (\(title.lowercased()))" : Renderer.lookNames[item.0].line,
             24, .regular, 0.75, 12)
    }
    return ctx.makeImage()
}
