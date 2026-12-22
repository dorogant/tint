// Port of `ReactiveShader.beams`, in its order and with its numbers. Moving
// heads on a truss along the top edge, and uplights in two wings along the
// floor, cut narrow cones through drifting haze, each with a hot core and a
// lens flare at its source, added together like real light. Everything else
// stays dark, so only the beams and flares are bright.
//
// Two passes, as on the Mac: the haze into a texture a quarter of the size
// each way (`haze_fragment`), then the light over it (`beams_fragment`).
//
// motion: haze clock, haze fill (mids), strobe flash, glow. size: width, height, heads, floor heads.
// haze: haze colour, neutral cover. average: palette average rgb, blur (1 as designed, 0 clearest, 2 a wash).
// heads: angle, intensity, spread, glint. tints: head colour, sin(angle).
// geometry: precomputed source x, dir x, dir y, spare.
// floor_heads: precomputed source x, dir x, dir y, intensity. floor_tints: colour, spread.
struct BeamUniforms {
    colors: array<vec4<f32>, 5>,
    motion: vec4<f32>,
    size: vec4<f32>,
    haze: vec4<f32>,
    average: vec4<f32>,
    heads: array<vec4<f32>, 8>,
    tints: array<vec4<f32>, 8>,
    geometry: array<vec4<f32>, 8>,
    floor_heads: array<vec4<f32>, 6>,
    floor_tints: array<vec4<f32>, 6>,
}

@group(0) @binding(0) var<uniform> u: BeamUniforms;
@group(0) @binding(1) var haze_map: texture_2d<f32>;
@group(0) @binding(2) var haze_sampler: sampler;

// What every beam of a pixel shares.
struct Air {
    density: f32,
    glow: f32,
    pixel: f32,
    pixel2: f32,
    // The blur setting as a width: a blurred beam is that much wider and
    // dimmer by `dim`, a clear one narrower and brighter.
    widen: f32,
    dim: f32,
}

// Light scattered by the haze along one cone, brightest at its core. Every
// profile is pre-filtered for the pixel size, so thin beams stay smooth.
fn beam(p: vec2<f32>, source: vec2<f32>, dir: vec2<f32>, spread: f32, intensity: f32, color: vec3<f32>,
        glint: f32, drift: f32, seed: f32, air: Air) -> vec3<f32> {
    let v = p - source;
    let along = dot(v, dir);
    if along <= 0.0 || intensity <= 0.001 {
        return vec3<f32>(0.0);
    }
    let across = dot(v, vec2<f32>(-dir.y, dir.x));
    let width = (0.006 + along * spread) * air.widen;
    let abs_across = abs(across);
    // Under a thousandth this far out.
    if abs_across > width * 6.0 + 3.0 * air.pixel {
        return vec3<f32>(0.0);
    }
    let across2 = across * across;
    let inv_width = 1.0 / width;
    let cone = line_profile(across2, width * 0.58, air.pixel2) * (0.12 + 0.88 * air.density) * 0.75;
    let spill = exp2((-0.08f * 1.44269504f) * across2 * inv_width * inv_width) * 0.05 * air.glow * air.density;
    // Hats: motes inside the beam catch the light as they drift down it. They
    // live in the beam's own coordinates, so they move with it and never sit
    // on the screen, and only the core shows them. Outside 1.2 * width the
    // core Gaussian is under 1e-10, so both core and mote noise are skipped.
    var core = 0.0;
    if abs_across < width * 1.2 + 3.0 * air.pixel {
        var motes = 0.0;
        if glint > 0.01 {
            let n = noise(vec2<f32>(along * 70.0 - drift * 4.0, across * inv_width * 2.5 + seed));
            motes = smoothstep(0.7, 1.0, n) * glint;
        }
        core = line_profile(across2, width * 0.17, air.pixel2) * exp2((-1.6f * 1.44269504f) * along)
            * (1.0 + 0.6 * glint + 1.5 * motes);
    }
    let gain = intensity * air.dim / (1.0 + along * along * 0.6) * smoothstep(0.0, 0.015, along);
    return (color * (cone + spill) + mix(color, vec3<f32>(1.0), 0.6) * (core * 0.6)) * gain;
}

// The lens at a beam's source: a hot disk, a soft halo and a sideways streak.
fn flare(p: vec2<f32>, source: vec2<f32>, intensity: f32, color: vec3<f32>, air: Air) -> vec3<f32> {
    let d = (p - source) / air.widen;
    let r2 = dot(d, d);
    // The halo is under a thousandth this far out.
    if r2 > 0.12 {
        return vec3<f32>(0.0);
    }
    let halo = exp2((-45.0f * 1.44269504f) * r2) * 0.16;
    var hot = 0.0;
    if r2 < 0.015 {
        hot += exp2((-1400.0f * 1.44269504f) * r2) * 1.6;
    }
    let dy2 = d.y * d.y;
    if dy2 < 0.005 {
        hot += exp2((dy2 * -3500.0 - abs(d.x) * 9.0) * 1.44269504) * 0.3;
    }
    return (mix(color, vec3<f32>(1.0), 0.75) * hot + color * halo) * (intensity * air.dim * (0.6 + 0.4 * air.glow));
}

// Stage fog: large, soft volumes that drift sideways and slowly curl, with
// gentler billows inside them, and nothing smaller than a tenth of the
// screen, so it reads as smoke rather than smudges on the glass. It's all
// soft, so it's drawn at a quarter of the resolution and filtered up by the
// beams pass. Writes the fog's density and a billow term, both about 0…1.
@fragment
fn haze_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let aspect = u.size.x / max(u.size.y, 1.0);
    let p = vec2<f32>(in.uv.x * aspect, in.uv.y);
    let t = u.motion.x;
    // A slow warp makes the volumes roll and curl instead of sliding as one.
    let warp = vec2<f32>(fbm(p * 0.6 + vec2<f32>(t * 0.03, 3.1)), fbm(p * 0.6 + vec2<f32>(7.4, -t * 0.025)));
    let q = p + (warp - 0.5) * 0.9;
    var fog = fbm(q * vec2<f32>(0.9, 1.3) + vec2<f32>(t * 0.05, -t * 0.012));
    // Every beam that crosses its thickest is at its brightest there, so that is thinned a little.
    let thick = max(fog - 0.42, 0.0);
    fog -= 1.1 * thick * thick;
    let billow = fbm(q * 1.6 + vec2<f32>(-t * 0.08, t * 0.03) + warp * 1.5);
    return vec4<f32>(fog, billow, 0.0, 1.0);
}

// A B-spline filtered sample from four bilinear taps: upscaling the
// quarter-resolution fog by four leaves no diamonds or creases.
fn smooth_sample(uv: vec2<f32>) -> vec2<f32> {
    let size = vec2<f32>(textureDimensions(haze_map));
    let inv_size = 1.0 / size;
    let st = uv * size - 0.5;
    let i = floor(st);
    let f = st - i;
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) * (1.0f / 6.0f);
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) * (1.0f / 6.0f);
    let w2 = (1.0 + 3.0 * f + 3.0 * f2 - 3.0 * f3) * (1.0f / 6.0f);
    let w3 = f3 * (1.0f / 6.0f);
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let h0 = (i - 0.5 + w1 / g0) * inv_size;
    let h1 = (i + 1.5 + w3 / g1) * inv_size;
    // The level is given because Direct3D can't take a gradient for it inside
    // the branches this is inlined next to; the fog has only the one level.
    return g0.y * (g0.x * textureSampleLevel(haze_map, haze_sampler, vec2<f32>(h0.x, h0.y), 0.0).xy
                 + g1.x * textureSampleLevel(haze_map, haze_sampler, vec2<f32>(h1.x, h0.y), 0.0).xy)
         + g1.y * (g0.x * textureSampleLevel(haze_map, haze_sampler, vec2<f32>(h0.x, h1.y), 0.0).xy
                 + g1.x * textureSampleLevel(haze_map, haze_sampler, vec2<f32>(h1.x, h1.y), 0.0).xy);
}

// One head on the truss: its beam, and its lens where the pixel is near enough.
fn truss_head(p: vec2<f32>, h: vec4<f32>, g: vec4<f32>, tint: vec4<f32>, seed: f32, motes: f32, drift: f32,
              near_truss: bool, air: Air) -> vec3<f32> {
    let source = vec2<f32>(g.x, 0.985);
    var light = beam(p, source, g.yz, h.z, h.y, tint.rgb, h.w * motes, drift, seed, air);
    if near_truss {
        light += flare(p, source, h.y, tint.rgb, air);
    }
    return light;
}

// One head on the floor. A pair that hasn't joined is skipped here as well as
// inside `beam`: on the Mac, with every head lit, when this skips nothing, the
// frame still took 0.93 ms without it and 0.86 with it (M3, 1589x1007).
fn floor_head(p: vec2<f32>, f: vec4<f32>, tint: vec4<f32>, aspect: f32, near_floor: bool, air: Air) -> vec3<f32> {
    if f.w <= 0.005 {
        return vec3<f32>(0.0);
    }
    var light = beam(p, vec2<f32>(f.x, 0.015), f.yz, tint.w, f.w, tint.rgb, 0.0, 0.0, 0.0, air);
    if near_floor {
        // The corner lenses sit just inside the frame.
        light += flare(p, vec2<f32>(clamp(f.x, 0.01, aspect - 0.01), 0.015), f.w, tint.rgb, air);
    }
    return light;
}

fn beams(in: Vertex) -> vec4<f32> {
    let aspect = u.size.x / max(u.size.y, 1.0);
    let pixel = 1.0 / max(u.size.y, 1.0);
    let p = vec2<f32>(in.uv.x * aspect, in.uv.y);
    let drift = u.motion.x;
    // The blur setting: beams and lenses from half as wide to a little over
    // twice, dimmer as they widen so a blurred frame is no brighter.
    let blur = u.average.w;
    let widen = select(mix(1.0, 2.2, blur - 1.0), mix(0.5, 1.0, blur), blur < 1.0);
    // The motes are sharp points of light; a blurred beam has none.
    let motes = saturate(2.0 - blur);

    // Textures run top-down.
    let fog_and_billow = smooth_sample(vec2<f32>(in.uv.x, 1.0 - in.uv.y));
    let smoke = fog_and_billow.x;
    let billow = fog_and_billow.y;
    let fill = u.motion.y;
    var air: Air;
    // Low contrast, like a room filled with fog: every beam shows along its
    // whole length and the volumes only thicken and thin it. Vocals and leads
    // thicken it further, so every beam glows fuller through it.
    air.density = max(0.12, 0.2 + 1.1 * smoke + 0.22 * (billow - 0.5)) * (1.0 + 0.5 * fill);
    air.glow = u.motion.w;
    air.pixel = pixel;
    air.pixel2 = 0.3 * pixel * pixel;
    air.widen = widen;
    air.dim = pow(widen, -0.9);

    // The heads one by one where Metal's has two loops that stop at the count:
    // a translated loop carries a guard against running for ever, and an index
    // that isn't a constant is clamped (see `fbm` in the prelude).
    var light = vec3<f32>(0.0);
    let count = i32(u.size.z);
    // A lens's halo reaches 0.347 of the height, further when it's blurred.
    let reach = 0.347 * max(widen, 1.0);
    let near_truss = p.y > 0.985 - reach;
    if count > 0 { light += truss_head(p, u.heads[0], u.geometry[0], u.tints[0], 0.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 1 { light += truss_head(p, u.heads[1], u.geometry[1], u.tints[1], 1.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 2 { light += truss_head(p, u.heads[2], u.geometry[2], u.tints[2], 2.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 3 { light += truss_head(p, u.heads[3], u.geometry[3], u.tints[3], 3.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 4 { light += truss_head(p, u.heads[4], u.geometry[4], u.tints[4], 4.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 5 { light += truss_head(p, u.heads[5], u.geometry[5], u.tints[5], 5.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 6 { light += truss_head(p, u.heads[6], u.geometry[6], u.tints[6], 6.0f * 3.7f, motes, drift, near_truss, air); }
    if count > 7 { light += truss_head(p, u.heads[7], u.geometry[7], u.tints[7], 7.0f * 3.7f, motes, drift, near_truss, air); }
    let floor_count = i32(u.size.w);
    let near_floor = p.y < 0.015 + reach;
    if floor_count > 0 { light += floor_head(p, u.floor_heads[0], u.floor_tints[0], aspect, near_floor, air); }
    if floor_count > 1 { light += floor_head(p, u.floor_heads[1], u.floor_tints[1], aspect, near_floor, air); }
    if floor_count > 2 { light += floor_head(p, u.floor_heads[2], u.floor_tints[2], aspect, near_floor, air); }
    if floor_count > 3 { light += floor_head(p, u.floor_heads[3], u.floor_tints[3], aspect, near_floor, air); }
    if floor_count > 4 { light += floor_head(p, u.floor_heads[4], u.floor_tints[4], aspect, near_floor, air); }
    if floor_count > 5 { light += floor_head(p, u.floor_heads[5], u.floor_tints[5], aspect, near_floor, air); }

    let average = u.average.rgb;
    // A neutral cover gets crisper light on darker smoke: white beams read as stage light, not fog.
    let neutral = u.haze.w;
    light *= 1.0 + 0.12 * neutral;
    // Away from the beams the fog is barely there: a faint, broad glow.
    var color = vec3<f32>(0.01, 0.011, 0.016) + average * smoke * 0.03 * (1.0 - 0.5 * neutral) + light;
    // Vocals and leads tint the fog with the cover's colour, in broad volumes only.
    color += u.haze.rgb * smoke * smoke * (fill * 0.4);
    // The opt-in strobe lights the whole haze, never more than three times a second.
    color += mix(average, vec3<f32>(1.0), 0.7) * (u.motion.z * (0.25 + 0.2 * air.density));
    // Highlights roll off toward white instead of clipping.
    color = 1.0 - exp2(color * (-1.15f * 1.442695f));
    // White words lie on this, though not on the lamps. With the knobs of Intense a pale cover's beams
    // light the thick of the smoke between them as well: such broad light is held under 0.62, and only
    // the beams themselves go past it, to white.
    let lit = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    let broad = smoothstep(0.5, 0.78, lit) * (1.0 - smoothstep(0.8, 1.0, lit)) * smoothstep(0.02, 0.2, min(p.y, 1.0 - p.y));
    color *= 1.0 - 0.12 * broad / max(lit, 0.5);
    let alpha = clamp(0.86 + dot(color, vec3<f32>(0.33)) * 0.3, 0.0, 0.97);
    // Premultiplied, to lie over the cover backdrop.
    return vec4<f32>(color * alpha + dither(in.position.xy), alpha);
}

@fragment
fn beams_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return beams(in);
}
