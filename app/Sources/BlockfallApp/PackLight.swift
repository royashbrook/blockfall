import Foundation
import simd

/// light.txt: everything a look says about light, sky, water and air (#369).
extension Look {
    static let fields: [PackField<Look>] = {
        var all: [PackField<Look>] = []
        func colour(_ section: String, _ name: String, _ help: String, _ at: WritableKeyPath<Look, Paint>) {
            all.append(PackField(section: section, name: name, help: help, kind: .colour, get: { .colour($0[keyPath: at].colour) },
                                 set: { if case .colour(let c) = $1 { $0[keyPath: at].colour = c } }))
        }
        func strength(_ section: String, _ name: String, _ help: String, _ most: Float, _ at: WritableKeyPath<Look, Paint>) {
            all.append(PackField(section: section, name: name, help: help, kind: .percent(0, most), get: { .number($0[keyPath: at].strength) },
                                 set: { if case .number(let n) = $1 { $0[keyPath: at].strength = n } }))
        }
        func number(_ section: String, _ name: String, _ help: String, _ kind: PackKind, _ at: WritableKeyPath<Look, Float>) {
            all.append(PackField(section: section, name: name, help: help, kind: kind, get: { .number($0[keyPath: at]) },
                                 set: { if case .number(let n) = $1 { $0[keyPath: at] = n } }))
        }
        func yes(_ section: String, _ name: String, _ help: String, _ at: WritableKeyPath<Look, Float>) {
            all.append(PackField(section: section, name: name, help: help, kind: .choice(["no", "yes"]), get: { .choice($0[keyPath: at] > 0.5 ? 1 : 0) },
                                 set: { if case .choice(let i) = $1 { $0[keyPath: at] = Float(i) } }))
        }
        for (i, when) in ["day", "sunset", "night"].enumerated() {
            colour(when, "sunlight", "the colour of what the sun shines on", \.sun[i])
            strength(when, "sunlight strength", "how strong the sun is", 2.5, \.sun[i])
            colour(when, "shade", "the colour of light in the shade, it comes from the sky", \.sky[i])
            strength(when, "shade strength", "how bright it is in the shade", 1.2, \.sky[i])
            colour(when, "light from below", "light that the ground throws back up", \.bounce[i])
            strength(when, "light from below strength", "how much of it", 1, \.bounce[i])
            colour(when, "sky above", "the sky straight above you", \.zenith[i])
            colour(when, "sky middle", "the sky half way up", \.mid[i])
            colour(when, "sky below", "the sky where it meets the land, and the haze far away", \.horizon[i])
            colour(when, "sky around the sun", "the glow around the sun or the moon", \.glow[i])
            colour(when, "clouds", "the bright side of the clouds", \.cloudLit[i])
            colour(when, "cloud shade", "the dark side of the clouds", \.cloudDim[i])
        }
        colour("plants", "grass", "the green of the grass", \.grass[0])
        colour("plants", "other grass", "a second green that drifts into the first", \.grass[1])
        colour("plants", "dry grass", "patches where it is dry", \.grass[2])
        colour("plants", "light through leaves", "the colour of the sun behind a leaf", \.leafSun)
        strength("plants", "light through leaves strength", "how much of it", 1, \.leafSun)
        number("plants", "leaves stay green", "how green leaves stay when the light is coloured", .percent(0, 1), \.leafGreen)
        all.append(PackField(section: "trees", name: "trees are made of", help: "leaves, balls of wool, or paper cut with scissors", kind: .choice(["leaves", "wool", "paper"]),
                             get: { .choice(Int($0.leaves)) }, set: { if case .choice(let i) = $1 { $0.leaves = Float(i) } }))
        number("trees", "big bunches", "0%: a small ball for every block, 100%: they grow together into big round shapes", .percent(0, 1), \.bunches)
        colour("trees", "oak leaves", "most trees", \.[block: 5])
        colour("trees", "birch leaves", "trees with a white trunk", \.[block: 27])
        colour("trees", "pine needles", "trees with a point on top", \.[block: 48])
        colour("trees", "other trees", "some trees have this colour instead", \.otherTrees)
        number("trees", "how many other trees", "0% is none", .percent(0, 0.6), \.otherTreesShare)
        colour("trees", "rare trees", "and a few have this one", \.rareTrees)
        number("trees", "how many rare trees", "0% is none", .percent(0, 0.4), \.rareTreesShare)
        colour("water", "deep water", "water where it is deep", \.deepWater)
        colour("water", "shallow water", "water at the shore", \.shallowWater)
        number("water", "sparkle", "how much the sun glitters on it", .percent(0, 1.5), \.sparkle)
        number("air", "how far you see", "in blocks, before the haze begins to hide things", .number(120, 600, "blocks"), \.haze.x)
        number("air", "haze begins", "small: early and slowly, big: far away and suddenly", .number(1, 3, ""), \.haze.y)
        number("air", "mist on the ground", "mist that lies low", .percent(0, 1), \.haze.z)
        number("air", "sun size", "how big the sun is", .number(1, 12, "degrees"), \.sunSize)
        number("air", "glow around the sun", "how far it shines into the sky", .percent(0, 1.5), \.sunGlow)
        number("clouds", "width", "how far they are pulled out to the side", .percent(0.4, 3), \.cloudShape.x)
        number("clouds", "soft edges", "0% is cut with scissors", .percent(0, 0.6), \.cloudShape.y)
        number("clouds", "billow", "how much they puff up", .percent(0, 1.5), \.cloudShape.z)
        number("clouds", "flat paint", "painted in flat patches", .percent(0, 1), \.cloudShape.w)
        number("paint", "colour strength", "100% is as mixed, more is stronger", .percent(0, 1.5), \.colour)
        colour("paint", "tint in the dark", "a colour that is mixed into everything dark", \.shade)
        strength("paint", "tint in the dark strength", "how much of it", 0.3, \.shade)
        number("paint", "light in steps", "light in flat steps, as in a picture book", .percent(0, 1), \.lightSteps)
        number("paint", "cut shadows", "shadow edges cut by hand", .percent(0, 1), \.cutShadows)
        number("paint", "brush strokes", "strokes of a brush on the land", .percent(0, 1), \.strokes)
        number("paint", "washes in the sky", "the sky laid on in uneven washes", .percent(0, 1), \.washes)
        number("paint", "shadow length", "how far a shadow reaches", .number(4, 24, "blocks"), \.shadowReach)
        colour("the grey", "paper", "what the Grey is drawn on", \.greyPaper)
        strength("the grey", "paper strength", "how bright the paper is", 1.4, \.greyPaper)
        yes("the grey", "page without colour", "yes: pale, like a page nobody has coloured in, no: a faded photograph", \.greyPage)
        return all
    }()
}
