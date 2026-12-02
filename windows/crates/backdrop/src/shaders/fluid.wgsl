// Port of `ReactiveShader.fluid`, in its order and with its numbers; only the
// two loops over the blobs are written out. Ink in water: the cover's
// colours ride slow blobs through a domain-warped current and merge where they
// meet. The bass breathes the field in from the centre, the glow swells on the
// brightest ink, the mids fill it out and the highs bring up its fine strands.
//
// motion: flow clock, energy, glow, detail (highs). size: width, height, breath (bass), body (mids).
// look: blur (1 as designed, 0 clearest, 2 a smooth wash), spares.
// blobs: precomputed centre x (aspect-scaled), centre y, inverse squared radius, spare.
struct FluidUniforms {
    colors: array<vec4<f32>, 5>,
    motion: vec4<f32>,
    size: vec4<f32>,
    look: vec4<f32>,
    blobs: array<vec4<f32>, 6>,
}

@group(0) @binding(0) var<uniform> u: FluidUniforms;

fn reach(w: vec2<f32>, blob: vec4<f32>) -> f32 {
    let d = w - blob.xy;
    return dot(d, d) * blob.z;
}

// A blob's light at `reach`: e^(-falloff * reach).
fn glow_of(reach: f32, falloff: f32) -> f32 {
    return exp2(reach * (-falloff * 1.44269504));
}

fn fluid(in: Vertex) -> vec4<f32> {
    let t = u.motion.x;
    let energy = u.motion.y;
    let glow = u.motion.z;
    let detail = u.motion.w;
    let body = u.size.w;
    // The blur setting, as how far it is turned toward clear or toward soft.
    // At 1 both are 0 and every line below is the look as designed.
    let sharp = saturate(1.0 - u.look.x);
    let soft = saturate(u.look.x - 1.0);
    let aspect = u.size.x / max(u.size.y, 1.0);
    let middle = vec2<f32>(0.5 * aspect, 0.5);
    var p = vec2<f32>(in.uv.x * aspect, in.uv.y);

    // Breath: the whole field draws in toward the centre with the bass and eases back.
    p = middle + (p - middle) * (1.0 - 0.035 * u.size.z);

    // Two layers of warp turn round blobs into swirling ink.
    let q = p * 1.3;
    let warp = vec2<f32>(fbm3(q + vec2<f32>(0.0, t * 0.12)), fbm3(q + vec2<f32>(5.2, 1.3) - t * 0.1));
    let qw = q + 2.8 * warp;
    let curl = vec2<f32>(fbm3(qw + vec2<f32>(1.7, 9.2) + t * 0.06),
                         fbm3(qw + vec2<f32>(8.3, 2.8) - t * 0.08));
    // Soft: the current barely stirs the ink, so the blobs stay round. Clear:
    // a finer current on top draws the ink out into threads.
    var w = p + (curl - 0.5) * (0.75 * (1.0 - 0.6 * soft));
    if sharp > 0.0 {
        let fine = qw * 2.3 + curl * 2.0;
        w += (vec2<f32>(fbm3(fine + vec2<f32>(3.1, t * 0.05)), fbm3(fine + vec2<f32>(-t * 0.045, 6.7))) - 0.5) * (0.22 * sharp);
    }
    // Clear: each colour keeps to the ink nearest its own blob, with an edge
    // where two meet. Soft: the colours run into each other further out.
    let keep = (1.0 + 3.0 * sharp - 0.45 * soft) * -1.44269504;

    // The six blobs one by one, in Metal's order, where Metal's has two loops
    // (see `fbm` for why). How far `w` is from each, in its own radii, squared.
    let r0 = reach(w, u.blobs[0]);
    let r1 = reach(w, u.blobs[1]);
    let r2 = reach(w, u.blobs[2]);
    let r3 = reach(w, u.blobs[3]);
    let r4 = reach(w, u.blobs[4]);
    let r5 = reach(w, u.blobs[5]);
    let nearest = min(min(min(r0, r1), min(r2, r3)), min(r4, r5));
    // The smallest `half` is 2^-24, so beyond a reach of 17 a blob adds nothing
    // to Metal's field and here still a little: under 4e-8, which the 10000
    // below turns into 0.0004 of the ink's light, a hundredth of a code value.
    let field = glow_of(r0, 1.0) + glow_of(r1, 1.0) + glow_of(r2, 1.0) + glow_of(r3, 1.0) + glow_of(r4, 1.0) + glow_of(r5, 1.0);
    let halo = glow_of(r0, 0.22) + glow_of(r1, 0.22) + glow_of(r2, 0.22) + glow_of(r3, 0.22) + glow_of(r4, 0.22) + glow_of(r5, 0.22);
    // Measured from the nearest blob, so a steep `keep` can't run every
    // share down to nothing far from the ink.
    let s0 = exp2((r0 - nearest) * keep);
    let s1 = exp2((r1 - nearest) * keep);
    let s2 = exp2((r2 - nearest) * keep);
    let s3 = exp2((r3 - nearest) * keep);
    let s4 = exp2((r4 - nearest) * keep);
    let s5 = exp2((r5 - nearest) * keep);
    // Six blobs share five colours: the sixth takes the first again.
    var ink = u.colors[0].rgb * s0 + u.colors[1].rgb * s1 + u.colors[2].rgb * s2 + u.colors[3].rgb * s3 + u.colors[4].rgb * s4
        + u.colors[0].rgb * s5;
    let shares = s0 + s1 + s2 + s3 + s4 + s5;
    // Far from every blob the ink still fades to dark water, as it did when
    // the shares were the field itself.
    ink *= min(1.0, field * 10000.0) / shares;
    // Pale covers keep their hue but not their lightness, or they'd wash the frame out.
    ink *= min(1.0, 0.42 / max(dot(ink, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.01));
    // Clear: the ink ends at an edge against the dark water. Soft: it thins out evenly.
    var fill = smoothstep(0.06 - 0.03 * body, 0.9 - 0.45 * sharp, field);
    fill = mix(fill, 0.5, 0.55 * soft);
    var strands = fbm(w * 2.4 + curl * 1.6 - t * 0.04);
    // The highs sharpen the strands: more contrast between thread and gap.
    strands = mix(strands, smoothstep(0.3, 0.75, strands), 0.6 * detail);
    // Clear: threads and gaps part further. Soft: they even out into one wash.
    strands = mix(strands, smoothstep(0.34, 0.66, strands), sharp);
    strands = mix(strands, 0.5, soft);
    // The threads carry more of the light as they sharpen, about a steady mean.
    let threads = 0.32 + 0.3 * sharp;

    var color = ink * (0.055 + 0.06 * strands);
    color += ink * fill * (0.39 - 0.5 * threads + threads * strands) * (0.8 + 0.25 * energy + 0.2 * body);
    // The glow blooms out of the bright ink with energy and kicks.
    let bloom = glow / (1.0 + 0.35 * glow);
    let core = smoothstep(0.35, 1.3, field);
    color += ink * (core * 0.75 + min(halo, 1.5) * 0.06) * bloom;
    color = limit_luma(color, 0.38, 0.6);
    let alpha = 0.9;
    // Premultiplied, to lie over the cover backdrop.
    return vec4<f32>(min(color, vec3<f32>(1.0)) * alpha + dither(in.position.xy), alpha);
}

@fragment
fn fluid_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return fluid(in);
}

@fragment
fn fluid_fragment_srgb(in: Vertex) -> @location(0) vec4<f32> {
    return encoded_for_srgb_target(fluid(in));
}
