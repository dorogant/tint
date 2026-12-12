/// Compiled with Metal at runtime so the CLT-only build needs no Metal compiler.
/// One library holds every live background; each gets its own pipeline, built once.
enum ReactiveShader {
    static let source = prelude + fluid + beams + rain + highway + sand

    /// The full-screen triangle, value noise, anti-aliased lines, dithering and
    /// the legibility limiter.
    private static let prelude = #"""
    #include <metal_stdlib>
    using namespace metal;
    struct Vertex { float4 position [[position]]; float2 uv; };
    vertex Vertex floeBackgroundVertex(uint id [[vertex_id]]) {
        float2 p = id == 0 ? float2(-1, -1) : (id == 1 ? float2(3, -1) : float2(-1, 3));
        return { float4(p, 0, 1), p * 0.5 + 0.5 };
    }
    static float hash21(float2 p) {
        p = fract(p * float2(123.34, 456.21));
        p += dot(p, p + 45.32);
        return fract(p.x * p.y);
    }
    static float noise(float2 p) {
        float2 i = floor(p), f = p - i;
        half2 s = half2(f * f * (3.0f - 2.0f * f));
        half a = half(hash21(i)), b = half(hash21(i + float2(1, 0)));
        half c = half(hash21(i + float2(0, 1))), d = half(hash21(i + float2(1, 1)));
        return float(mix(mix(a, b, s.x), mix(c, d, s.x), s.y));
    }
    static float fbm(float2 p) {
        float sum = 0, amplitude = 0.5;
        for (int i = 0; i < 4; i++) {
            sum += amplitude * noise(p);
            p = float2(0.8f * p.x - 0.6f * p.y, 0.6f * p.x + 0.8f * p.y) * 2.03f + 17.1f;
            amplitude *= 0.5f;
        }
        return sum * (1.0f / 0.9375f);
    }
    /// Three-octave fbm for low-frequency domain warps where the fourth octave
    /// (1/16 amplitude) is smoothed away by the next warp layer anyway.
    static float fbm3(float2 p) {
        float sum = 0.5f * noise(p);
        p = float2(0.8f * p.x - 0.6f * p.y, 0.6f * p.x + 0.8f * p.y) * 2.03f + 17.1f;
        sum += 0.25f * noise(p);
        p = float2(0.8f * p.x - 0.6f * p.y, 0.6f * p.x + 0.8f * p.y) * 2.03f + 17.1f;
        sum += 0.125f * noise(p);
        return sum * (1.0f / 0.875f);
    }
    /// A Gaussian line profile pre-filtered for the pixel footprint: a line
    /// thinner than a pixel widens to one and dims to match, so its light is
    /// kept but it never breaks into stair steps.
    static float line(float across2, float sigma, float pixel2) {
        float s2 = sigma * sigma + pixel2;
        return exp2((-0.5f * 1.44269504f) * across2 / s2) * sigma * rsqrt(s2);
    }
    /// Interleaved gradient noise, plus or minus half a code value, so dark
    /// gradients don't band in 8 bits.
    static half dither(float2 pixel) {
        return half((fract(52.9829189f * fract(dot(pixel, float2(0.06711056f, 0.00583715f)))) - 0.5f) * (1.0f / 255.0f));
    }
    /// White text stays readable: luma above the knee is compressed so it never
    /// passes the limit, keeping the colour's hue.
    static half3 limitLuma(half3 c, half knee, half limit) {
        c = max(c, 0.0h);
        half y = dot(c, half3(0.2126h, 0.7152h, 0.0722h));
        if (y <= knee) return c;
        half range = limit - knee;
        return c * ((knee + range * (1.0h - exp2((-(y - knee) / range) * 1.442695h))) / y);
    }

    """#

    /// Ink in water: the cover's colours ride slow blobs through a domain-warped
    /// current and merge where they meet. The bass breathes the field in from
    /// the centre, the glow swells on the brightest ink, the mids fill it out
    /// and the highs bring up its fine strands.
    private static let fluid = #"""
    // motion: flow clock, energy, glow, detail (highs). size: width, height, breath (bass), body (mids).
    // look: blur (1 as designed, 0 clearest, 2 a smooth wash), spares.
    // blobs: precomputed centre x (aspect-scaled), centre y, inverse squared radius, spare.
    struct FluidUniforms { float4 colors[5]; float4 motion; float4 size; float4 look; float4 blobs[6]; };
    fragment half4 floeFluidFragment(Vertex in [[stage_in]], constant FluidUniforms& u [[buffer(0)]]) {
        float t = u.motion.x;
        half energy = half(u.motion.y);
        half glow = half(u.motion.z);
        half detail = half(u.motion.w);
        half body = half(u.size.w);
        // The blur setting, as how far it is turned toward clear or toward soft.
        // At 1 both are 0 and every line below is the look as designed, at the
        // same cost (M3, 973x616: 0.41 ms a frame; 0.57 fully clear, for the
        // finer current, and 0.44 fully soft).
        float sharp = saturate(1.0f - u.look.x), soft = saturate(u.look.x - 1.0f);
        float aspect = u.size.x / max(u.size.y, 1.0f);
        float2 middle = float2(0.5f * aspect, 0.5f);
        float2 p = float2(in.uv.x * aspect, in.uv.y);

        // Breath: the whole field draws in toward the centre with the bass and eases back.
        p = middle + (p - middle) * (1.0f - 0.035f * u.size.z);

        // Two layers of warp turn round blobs into swirling ink.
        float2 q = p * 1.3f;
        float2 warp = float2(fbm3(q + float2(0, t * 0.12f)), fbm3(q + float2(5.2f, 1.3f) - t * 0.1f));
        float2 qw = q + 2.8f * warp;
        float2 curl = float2(fbm3(qw + float2(1.7f, 9.2f) + t * 0.06f),
                             fbm3(qw + float2(8.3f, 2.8f) - t * 0.08f));
        // Soft: the current barely stirs the ink, so the blobs stay round. Clear:
        // a finer current on top draws the ink out into threads.
        float2 w = p + (curl - 0.5f) * (0.75f * (1.0f - 0.6f * soft));
        if (sharp > 0.0f) {
            float2 fine = qw * 2.3f + curl * 2.0f;
            w += (float2(fbm3(fine + float2(3.1f, t * 0.05f)), fbm3(fine + float2(-t * 0.045f, 6.7f))) - 0.5f) * (0.22f * sharp);
        }
        // Clear: each colour keeps to the ink nearest its own blob, with an edge
        // where two meet. Soft: the colours run into each other further out.
        float keep = (1.0f + 3.0f * sharp - 0.45f * soft) * -1.44269504f;

        half3 ink = 0;
        half field = 0, halo = 0, shares = 0;
        float reach[6];
        float nearest = 1e9f;
        for (int i = 0; i < 6; i++) {
            float4 b = u.blobs[i];
            float2 d = w - b.xy;
            float d2 = dot(d, d) * b.z;
            reach[i] = d2;
            nearest = min(nearest, d2);
            field += half(exp2(d2 * -1.44269504f));
            halo += half(exp2(d2 * (-0.22f * 1.44269504f)));
        }
        // Measured from the nearest blob, so a steep `keep` can't run every
        // share down to nothing far from the ink.
        for (int i = 0; i < 6; i++) {
            half share = half(exp2((reach[i] - nearest) * keep));
            ink += half3(u.colors[i % 5].rgb) * share;
            shares += share;
        }
        // Far from every blob the ink still fades to dark water, as it did when
        // the shares were the field itself.
        ink *= min(1.0h, field * 10000.0h) / shares;
        // Pale covers keep their hue but not their lightness, or they'd wash the frame out.
        ink *= min(1.0h, 0.42h / max(dot(ink, half3(0.2126h, 0.7152h, 0.0722h)), 0.01h));
        // Clear: the ink ends at an edge against the dark water. Soft: it thins out evenly.
        half fill = smoothstep(0.06h - 0.03h * body, half(0.9f - 0.45f * sharp), field);
        fill = mix(fill, 0.5h, half(0.55f * soft));
        half strands = half(fbm(w * 2.4f + curl * 1.6f - t * 0.04f));
        // The highs sharpen the strands: more contrast between thread and gap.
        strands = mix(strands, smoothstep(0.3h, 0.75h, strands), 0.6h * detail);
        // Clear: threads and gaps part further. Soft: they even out into one wash.
        strands = mix(strands, smoothstep(0.34h, 0.66h, strands), half(sharp));
        strands = mix(strands, 0.5h, half(soft));
        // The threads carry more of the light as they sharpen, about a steady mean.
        half threads = half(0.32f + 0.3f * sharp);

        half3 color = ink * (0.055h + 0.06h * strands);
        color += ink * fill * (0.39h - 0.5h * threads + threads * strands) * (0.8h + 0.25h * energy + 0.2h * body);
        // The glow blooms out of the bright ink with energy and kicks.
        half bloom = glow / (1.0h + 0.35h * glow);
        half core = smoothstep(0.35h, 1.3h, field);
        color += ink * (core * 0.75h + min(halo, 1.5h) * 0.06h) * bloom;
        color = limitLuma(color, 0.38h, 0.6h);
        half alpha = 0.9h;
        return half4(min(color, 1.0h) * alpha + dither(in.position.xy), alpha); // premultiplied, over the cover backdrop
    }

    """#

    /// Moving heads on a truss along the top edge, and uplights in two wings
    /// along the floor, cut narrow cones through drifting haze, each with a hot
    /// core and a lens flare at its source, added together like real light.
    /// Everything else stays dark, so only the beams and flares are bright.
    private static let beams = #"""
    // motion: haze clock, haze fill (mids), strobe flash, glow. size: width, height, heads, floor heads.
    // haze: haze colour, neutral cover. average: palette average rgb, blur (1 as designed, 0 clearest, 2 a wash).
    // heads: angle, intensity, spread, glint. tints: head colour, sin(angle).
    // geometry: precomputed source x, dir x, dir y, spare.
    // floorHeads: precomputed source x, dir x, dir y, intensity. floorTints: colour, spread.
    struct BeamUniforms {
        float4 colors[5]; float4 motion; float4 size; float4 haze; float4 average;
        float4 heads[8]; float4 tints[8]; float4 geometry[8]; float4 floorHeads[6]; float4 floorTints[6];
    };
    /// Light scattered by the haze along one cone, brightest at its core. Every
    /// profile is pre-filtered for the pixel size, so thin beams stay smooth.
    /// `widen` is the blur setting as a width: a blurred beam is that much wider
    /// and dimmer by `dim`, a clear one narrower and brighter.
    static half3 beam(float2 p, float2 source, float2 dir, float spread, float intensity, half3 color,
                      float density, float glow, float glint, float pixel, float pixel2, float drift, float seed,
                      float widen, float dim) {
        float2 v = p - source;
        float along = dot(v, dir);
        if (along <= 0 || intensity <= 0.001f) return 0;
        float across = dot(v, float2(-dir.y, dir.x));
        float width = (0.006f + along * spread) * widen;
        float absAcross = abs(across);
        if (absAcross > width * 6.0f + 3.0f * pixel) return 0; // under a thousandth this far out
        float across2 = across * across;
        float invWidth = 1.0f / width;
        float cone = line(across2, width * 0.58f, pixel2) * (0.12f + 0.88f * density) * 0.75f;
        float spill = exp2((-0.08f * 1.44269504f) * across2 * invWidth * invWidth) * 0.05f * glow * density;
        // Hats: motes inside the beam catch the light as they drift down it. They
        // live in the beam's own coordinates, so they move with it and never sit
        // on the screen, and only the core shows them. Outside 1.2 * width the
        // core Gaussian is under 1e-10, so both core and mote noise are skipped.
        half core = 0;
        if (absAcross < width * 1.2f + 3.0f * pixel) {
            float motes = 0;
            if (glint > 0.01f) {
                float n = noise(float2(along * 70.0f - drift * 4.0f, across * invWidth * 2.5f + seed));
                motes = smoothstep(0.7f, 1.0f, n) * glint;
            }
            core = half(line(across2, width * 0.17f, pixel2) * exp2((-1.6f * 1.44269504f) * along)
                        * (1.0f + 0.6f * glint + 1.5f * motes));
        }
        half gain = half(intensity * dim / (1.0f + along * along * 0.6f) * smoothstep(0.0f, 0.015f, along));
        return (color * half(cone + spill) + mix(color, half3(1.0h), 0.6h) * (core * 0.6h)) * gain;
    }
    /// The lens at a beam's source: a hot disk, a soft halo and a sideways streak.
    static half3 flare(float2 p, float2 source, float intensity, half3 color, float glow, float widen, float dim) {
        float2 d = (p - source) / widen;
        float r2 = dot(d, d);
        if (r2 > 0.12f) return 0; // the halo is under a thousandth this far out
        half halo = half(exp2((-45.0f * 1.44269504f) * r2) * 0.16f);
        half hot = 0;
        if (r2 < 0.015f) {
            hot += half(exp2((-1400.0f * 1.44269504f) * r2) * 1.6f);
        }
        float dy2 = d.y * d.y;
        if (dy2 < 0.005f) {
            hot += half(exp2((dy2 * -3500.0f - abs(d.x) * 9.0f) * 1.44269504f) * 0.3f);
        }
        return (mix(color, half3(1.0h), 0.75h) * hot + color * halo) * half(intensity * dim * (0.6f + 0.4f * glow));
    }
    /// Stage fog: large, soft volumes that drift sideways and slowly curl, with
    /// gentler billows inside them, and nothing smaller than a tenth of the
    /// screen, so it reads as smoke rather than smudges on the glass. It's all
    /// soft, so it's drawn at a quarter of the resolution and filtered up by the
    /// beams pass. Returns the fog's density and a billow term, both about 0…1.
    fragment half2 floeHazeFragment(Vertex in [[stage_in]], constant BeamUniforms& u [[buffer(0)]]) {
        float aspect = u.size.x / max(u.size.y, 1.0f);
        float2 p = float2(in.uv.x * aspect, in.uv.y);
        float t = u.motion.x;
        // A slow warp makes the volumes roll and curl instead of sliding as one.
        float2 warp = float2(fbm(p * 0.6f + float2(t * 0.03f, 3.1f)), fbm(p * 0.6f + float2(7.4f, -t * 0.025f)));
        float2 q = p + (warp - 0.5f) * 0.9f;
        float fog = fbm(q * float2(0.9f, 1.3f) + float2(t * 0.05f, -t * 0.012f));
        float billow = fbm(q * 1.6f + float2(-t * 0.08f, t * 0.03f) + warp * 1.5f);
        return half2(half(fog), half(billow));
    }
    /// A B-spline filtered sample from four bilinear taps: upscaling the
    /// quarter-resolution fog by four leaves no diamonds or creases.
    static half2 smoothSample(texture2d<half> map, float2 uv) {
        constexpr sampler filtered(filter::linear, address::clamp_to_edge);
        float2 size = float2(map.get_width(), map.get_height());
        float2 invSize = 1.0f / size;
        float2 st = uv * size - 0.5f;
        float2 i = floor(st), f = st - i;
        float2 f2 = f * f, f3 = f2 * f;
        float2 w0 = (1.0f - 3.0f * f + 3.0f * f2 - f3) * (1.0f / 6.0f);
        float2 w1 = (4.0f - 6.0f * f2 + 3.0f * f3) * (1.0f / 6.0f);
        float2 w2 = (1.0f + 3.0f * f + 3.0f * f2 - 3.0f * f3) * (1.0f / 6.0f);
        float2 w3 = f3 * (1.0f / 6.0f);
        float2 g0 = w0 + w1, g1 = w2 + w3;
        float2 h0 = (i - 0.5f + w1 / g0) * invSize, h1 = (i + 1.5f + w3 / g1) * invSize;
        half2 gx = half2(g0.x, g1.x), gy = half2(g0.y, g1.y);
        return gy.x * (gx.x * map.sample(filtered, float2(h0.x, h0.y)).xy + gx.y * map.sample(filtered, float2(h1.x, h0.y)).xy)
             + gy.y * (gx.x * map.sample(filtered, float2(h0.x, h1.y)).xy + gx.y * map.sample(filtered, float2(h1.x, h1.y)).xy);
    }
    fragment half4 floeBeamsFragment(Vertex in [[stage_in]], constant BeamUniforms& u [[buffer(0)]],
                                     texture2d<half> hazeMap [[texture(0)]]) {
        float aspect = u.size.x / max(u.size.y, 1.0f);
        float pixel = 1.0f / max(u.size.y, 1.0f);
        float pixel2 = 0.3f * pixel * pixel;
        float2 p = float2(in.uv.x * aspect, in.uv.y);
        float haze = u.motion.x;
        float glow = u.motion.w;
        // The blur setting: beams and lenses from half as wide to a little over
        // twice, dimmer as they widen so a blurred frame is no brighter. Wider
        // beams cover more pixels (M3, 1589x1007, a drop with every head lit:
        // 0.87 ms a frame as designed, 0.79 fully clear, 1.13 fully soft).
        float blur = u.average.w;
        float widen = blur < 1.0f ? mix(0.5f, 1.0f, blur) : mix(1.0f, 2.2f, blur - 1.0f);
        float dim = pow(widen, -0.9f);
        // The motes are sharp points of light; a blurred beam has none.
        float motes = saturate(2.0f - blur);

        half2 fogAndBillow = smoothSample(hazeMap, float2(in.uv.x, 1.0f - in.uv.y)); // textures run top-down
        float smoke = float(fogAndBillow.x), billow = float(fogAndBillow.y);
        float fill = u.motion.y;
        // Low contrast, like a room filled with fog: every beam shows along its
        // whole length and the volumes only thicken and thin it. Vocals and leads
        // thicken it further, so every beam glows fuller through it.
        float density = max(0.12f, 0.2f + 1.1f * smoke + 0.22f * (billow - 0.5f)) * (1.0f + 0.5f * fill);

        half3 light = 0;
        int count = int(u.size.z);
        // A lens's halo reaches 0.347 of the height, further when it's blurred.
        float reach = 0.347f * max(widen, 1.0f);
        bool nearTruss = p.y > 0.985f - reach;
        for (int i = 0; i < 8; i++) {
            if (i >= count) break;
            float4 h = u.heads[i];
            float4 g = u.geometry[i];
            half3 color = half3(u.tints[i].rgb);
            float2 source = float2(g.x, 0.985f);
            light += beam(p, source, g.yz, h.z, h.y, color, density, glow, h.w * motes, pixel, pixel2, haze, float(i) * 3.7f, widen, dim);
            if (nearTruss) {
                light += flare(p, source, h.y, color, glow, widen, dim);
            }
        }
        // Six floor heads in place of the two corner beams cost GPU time in step
        // with the beams lit (M3, 1589x1007, before and after back to back):
        // 0.62–0.72 ms a frame before; now 0.86–0.90 on a drop with all six lit,
        // 0.81–0.87 in a steady groove with four, 0.59–0.64 in a quiet passage.
        int floorCount = int(u.size.w);
        bool nearFloor = p.y < 0.015f + reach;
        for (int i = 0; i < 6; i++) {
            if (i >= floorCount) break;
            float4 f = u.floorHeads[i];
            // A pair that hasn't joined is skipped. Keep this line even if it looks
            // redundant with the check inside beam(): measured with every head lit,
            // when it skips nothing, the frame still took 0.93 ms without it and
            // 0.86 with it (M3, 1589x1007), and an unrolled loop took 0.91.
            if (f.w <= 0.005f) continue;
            float4 tint = u.floorTints[i];
            half3 color = half3(tint.rgb);
            light += beam(p, float2(f.x, 0.015f), f.yz, tint.w, f.w, color, density, glow, 0, pixel, pixel2, 0, 0, widen, dim);
            if (nearFloor) {
                // The corner lenses sit just inside the frame.
                light += flare(p, float2(clamp(f.x, 0.01f, aspect - 0.01f), 0.015f), f.w, color, glow, widen, dim);
            }
        }

        half3 average = half3(u.average.rgb);
        // A neutral cover gets crisper light on darker smoke: white beams read as stage light, not fog.
        half neutral = half(u.haze.w);
        light *= 1.0h + 0.12h * neutral;
        // Away from the beams the fog is barely there: a faint, broad glow.
        half hSmoke = fogAndBillow.x;
        half3 color = half3(0.01h, 0.011h, 0.016h) + average * hSmoke * 0.03h * (1.0h - 0.5h * neutral) + light;
        // Vocals and leads tint the fog with the cover's colour, in broad volumes only.
        color += half3(u.haze.rgb) * hSmoke * hSmoke * half(fill * 0.4f);
        // The opt-in strobe lights the whole haze, never more than three times a second.
        color += mix(average, half3(1.0h), 0.7h) * half(u.motion.z * (0.25f + 0.2f * density));
        color = 1.0h - exp2(color * (-1.15h * 1.442695h)); // highlights roll off toward white instead of clipping
        half alpha = clamp(0.86h + dot(color, half3(0.33h)) * 0.3h, 0.0h, 0.97h);
        return half4(color * alpha + dither(in.position.xy), alpha); // premultiplied, over the cover backdrop
    }
    """#

    /// A window at night in the rain. Beyond the glass the cover's colours hang
    /// as a slow haze, with tall smears of light the way a wet street returns
    /// its lamps; the mist on the pane puts all of it out of focus. A drop is a
    /// small lens: it shows the same view sharper, upside down and wide.
    ///
    /// How hard it rains follows the song. Each kick lands a few heavy drops
    /// and shakes the pane, the voice swells the lights, the hats glint on the
    /// drops. Nothing behind the glass has an edge (the owner's call,
    /// 2026-11-29: out-of-focus discs "don't really fit"). With the strobe
    /// setting on there is lightning, far off: it lights the mist, not the street.
    private static let rain = #"""
    // colors: the cover's five, as linear light. motion: clock, running clock, rain amount, pane jolt.
    // size: width, height, haze level, spare. light: glint (hats), lightning, blur setting, spare.
    // pale: the glints' colour. kicks: age, seed, strength, spare.
    // lamps: x (aspect-scaled), y, half height, spare. tints: each lamp's light, already scaled.
    struct RainPaneUniforms {
        float4 motion; float4 size; float4 light; float4 kicks[3];
    };
    struct RainUniforms {
        RainPaneUniforms pane; float4 colors[5]; float4 pale;
        float4 lamps[10]; float4 tints[10];
    };
    static float rainHash(float n) { return hash21(float2(n, n * 0.618f + 3.1f)); }
    static float2 rainHash2(float2 p) { return float2(hash21(p), hash21(p + float2(17.17f, 31.7f))); }

    /// Drops that run down the pane. Each lives in one cell of a grid that
    /// itself slides down; inside its cell the drop climbs at the same pace, so
    /// it hangs still on the glass, then lets go and runs a cell's height. xy:
    /// which way the drop bends the view, z: how far it has cleared the mist.
    static float3 rainRunning(float2 uv, float scale, float phase, float seed, float amount) {
        const float wide = 3.2f;
        float2 st = uv * scale * float2(wide, 1.0f);
        st.y += rainHash(floor(st.x) * 7.3f + seed) * 10.0f + phase;
        float2 id = floor(st), gv = st - id - 0.5f;
        float n = hash21(id + seed);
        // More rain puts a drop in more of the cells; a drop grows in as its turn comes.
        float on = smoothstep(0.0f, 0.15f, amount * 1.15f - n);
        if (on < 0.01f) return float3(0.0f);
        float tau = fract(phase + n * 17.0f);
        float yl = tau < 0.7f ? tau - 0.35f : 0.35f - 0.7f * smoothstep(0.7f, 1.0f, tau);
        float xc = (n - 0.5f) * 0.4f + 0.05f * sin(uv.y * scale * 9.0f + n * 6.28f);
        float2 p = gv - float2(xc, yl);
        p.x /= wide;
        float run = smoothstep(0.7f, 0.8f, tau) * (1.0f - smoothstep(0.9f, 1.0f, tau));
        // Stretched while it runs, and always a little heavier below.
        float2 q = float2(p.x, p.y * (1.0f - 0.3f * run) + p.x * p.x * 6.0f);
        float r = (0.04f + 0.035f * hash21(id + 3.0f + seed)) * on;
        float m = 1.0f - smoothstep(r * 0.55f, r, length(q));
        float2 off = q / r * m;
        // What it leaves behind: a wiped path, and beads that shrink as they dry.
        float above = gv.y - yl, w = r * 0.7f;
        float trail = (1.0f - smoothstep(w * 0.4f, w, abs(p.x))) * smoothstep(0.0f, 0.05f, above) * (1.0f - smoothstep(0.0f, 0.6f, above));
        float2 tp = float2(p.x, (fract(gv.y * 9.0f + n * 5.0f) - 0.5f) / 9.0f);
        float tr = r * 0.4f * (1.0f - smoothstep(0.05f, 0.6f, above)) * step(0.03f, above);
        float tm = tr > 0.0005f ? 1.0f - smoothstep(tr * 0.5f, tr, length(tp)) : 0.0f;
        off += tp / max(tr, 0.0005f) * tm;
        return float3(off, max(max(m, tm), trail * 0.65f));
    }

    /// Small drops that land, sit and dry.
    static float3 rainSitting(float2 uv, float scale, float clock, float amount) {
        float2 st = uv * scale, id = floor(st), gv = st - id - 0.5f;
        float epoch = clock * 0.1f + hash21(id) * 7.0f, born = floor(epoch), life = epoch - born;
        float2 r = rainHash2(id + born * 13.1f);
        float here = smoothstep(0.0f, 0.1f, 0.2f + 0.65f * amount - r.y);
        if (here <= 0.0f) return float3(0.0f);
        float2 d = gv - (rainHash2(id + born * 5.7f) - 0.5f) * 0.6f;
        float size = (0.08f + 0.2f * r.x) * smoothstep(0.0f, 0.03f, life) * (1.0f - life) * here;
        float m = 1.0f - smoothstep(size * 0.5f, size, length(d));
        return float3(d / max(size, 0.001f) * m, m);
    }

    /// Heavy drops that hit the pane on a kick, with the ring each throws.
    static float3 rainStruck(float2 uv, constant RainPaneUniforms& u) {
        float3 acc = float3(0.0f);
        for (int k = 0; k < 3; k++) {
            float age = u.kicks[k].x, seed = u.kicks[k].y, strength = u.kicks[k].z;
            if (strength <= 0.0f || age > 2.6f) continue;
            float2 st = uv * 4.2f + seed * float2(3.1f, 7.7f), id = floor(st), gv = st - id - 0.5f;
            float2 r = rainHash2(id + seed);
            if (r.x > 0.1f + 0.12f * strength) continue;
            float2 d2 = gv - (rainHash2(id + seed + 9.0f) - 0.5f) * 0.3f;
            float d = length(d2);
            float size = (0.09f + 0.08f * r.y) * smoothstep(0.0f, 0.05f, age) * (1.0f - smoothstep(1.2f, 2.6f, age));
            float m = 1.0f - smoothstep(size * 0.5f, size, d);
            // The ring stays inside the drop's own cell, or the next cell would cut it.
            float e = (d - size - age * 0.45f) / 0.02f;
            float ring = exp(-e * e) * (1.0f - smoothstep(0.0f, 0.4f, age));
            acc.xy += d2 / max(size, 0.001f) * m + d2 / max(d, 0.001f) * ring * 0.7f;
            acc.z = max(acc.z, max(m, ring * 0.5f));
        }
        return acc;
    }

    /// What is beyond the glass. `blur` is how far out of focus this bit of
    /// glass puts it: the mist smears a lamp wide, a drop draws it thin.
    static float3 rainBeyond(float2 uv, float blur, float aspect, constant RainUniforms& u) {
        float2 q = float2(uv.x / aspect, uv.y);
        float t = u.pane.motion.x * 0.05f;
        float n1 = 0.5f + 0.5f * sin(q.x * 3.1f + t * 2.0f + sin(q.y * 2.3f - t) * 1.4f);
        float n2 = 0.5f + 0.5f * sin(q.y * 2.7f - t * 1.6f + sin(q.x * 3.7f + t * 1.3f) * 1.7f);
        float3 c = mix(mix(u.colors[1].rgb, u.colors[0].rgb, n1), mix(u.colors[3].rgb, u.colors[2].rgb, n2 * 0.6f),
                       0.45f + 0.25f * sin(q.x * 2.0f + q.y * 3.0f + t * 3.0f));
        c *= u.pane.size.z * (1.0f - smoothstep(0.1f, 1.2f, uv.y));
        // The night itself. Small on purpose: the gamma at the end lifts 0.003 of light to 0.09 of luma.
        c += float3(0.0004f, 0.0006f, 0.0014f);
        for (int i = 0; i < 10; i++) {
            float4 lamp = u.lamps[i];
            float2 s = float2(0.018f + blur * 0.075f, lamp.z + blur * 0.08f);
            float2 d = (uv - lamp.xy) / s;
            // The same light whatever it is spread over.
            c += u.tints[i].rgb * (exp(-dot(d, d)) * 0.006f / (s.x * s.y));
        }
        return c;
    }

    fragment half4 floeRainFragment(Vertex in [[stage_in]], constant RainUniforms& u [[buffer(0)]]) {
        float aspect = u.pane.size.x / max(u.pane.size.y, 1.0f);
        float2 uv = float2(in.uv.x * aspect, in.uv.y + u.pane.motion.w);
        float phase = u.pane.motion.y, amount = u.pane.motion.z;
        float3 a = rainRunning(uv, 2.2f, phase, 0.0f, amount);
        float3 b = rainRunning(uv * 1.3f + 3.7f, 3.3f, phase * 1.4f, 11.0f, amount);
        float3 s1 = rainSitting(uv, 27.0f, u.pane.motion.x, amount), s2 = rainSitting(uv + 5.3f, 13.0f, u.pane.motion.x, amount);
        float3 k = rainStruck(uv, u.pane);
        float2 off = a.xy + b.xy + s1.xy * 0.6f + s2.xy * 0.7f + k.xy;
        float clear = saturate(max(max(a.z, b.z), max(max(s1.z, s2.z), k.z)));
        // The blur setting is the mist: none of it at 0, so the lamps stand clear
        // and the drops are at their sharpest; at 2 the pane is all but fogged
        // over and the drops are only a faint grain in it.
        float soft = u.pane.light.z;
        float mist = 0.25f + 0.7f * soft;
        float drops = soft < 1.0f ? mix(1.25f, 1.0f, soft) : mix(1.0f, 0.4f, soft - 1.0f);
        float3 col = rainBeyond(uv - off * (0.16f * drops), mix(mist, min(mist, 0.2f + 0.3f * max(soft - 1.0f, 0.0f)), clear), aspect, u)
            * (1.0f + 0.5f * clear * drops);
        // A darker rim and a glint on the side the light comes from give a drop its body.
        col *= 1.0f - 0.3f * drops * smoothstep(0.6f, 1.0f, saturate(length(off))) * clear;
        float glint = pow(saturate(dot(off, float2(0.5f, 0.86f))), 5.0f) * clear * drops;
        col += glint * (float3(0.09f, 0.1f, 0.12f) + u.pale.rgb * (0.1f + 0.6f * u.pane.light.x));
        col += float3(0.0004f, 0.0006f, 0.001f) * (1.0f - clear);
        // Lightning lights the mist from above, and every drop catches it.
        col += u.pane.light.y * (glint * 1.5f + float3(0.23f, 0.26f, 0.34f) * smoothstep(-0.2f, 1.1f, in.uv.y) * (0.25f + 0.75f * (1.0f - clear)));
        col = 1.0f - exp(col * -1.5f); // lamps roll off toward white instead of clipping
        float2 v = in.uv - 0.5f;
        col *= 1.0f - dot(v, v) * 0.7f;
        half3 color = limitLuma(half3(pow(max(col, 0.0f), float3(1.0f / 2.2f))), 0.38h, 0.6h);
        // Opaque: nothing of the cover backdrop shows through a pane this dark, and a layer the
        // compositor needn't blend with what is under it is one fewer to pay for at every frame.
        return half4(min(color, 1.0h) * 0.9h + dither(in.position.xy), 1.0h);
    }
    """#

    /// A highway across the back of a rainy night, seen through the same wet
    /// pane as Rain. Three steps, as a camera does it: the street is drawn
    /// sharp, in light that goes far above white (a head lamp is hundreds of
    /// times a wall); that picture is put out of focus, so each lamp spreads
    /// into a disc and the bright ones bloom; and the pane goes over it, where
    /// the mist shows the soft picture and each drop the sharp one, upside down.
    ///
    /// Traffic thickens and speeds up with the song, tail lamps flare on the
    /// kick, the road's lamps follow the voice and the masts' beacons keep the
    /// beat. The road's lamps and the sky take half their colour from the cover
    /// and the hoarding all of it; head lamps stay white and tail lamps red,
    /// or it would not read as a road.
    private static let highway = #"""
    // colors: head lamps, tail lamps, the road's lamps, indicators, the hoarding's two (all linear light).
    // motion: clock, the lamps' level, brake (the kick), beacon. size: width, height, glow, spare.
    // cars: x (aspect-scaled), lane (0 nearest), kind (0 saloon, 1 estate, 2 van, 3 lorry), seed.
    struct HighwayUniforms { float4 colors[6]; float4 motion; float4 size; float4 cars[10]; };
    // spread: the disc's radius (as a share of the height), aspect, how many taps (64 at most), which size of the picture to read.
    // shape: 1 for a spread that fades out toward its rim, 0 for a lens's even disc; spares.
    struct DefocusUniforms { float4 spread; float4 shape; };
    constexpr sampler hwSampler(filter::linear, mip_filter::linear, address::clamp_to_edge);
    /// The pictures are drawn with y up and read back with y down.
    static float2 hwTex(float2 uv) { return float2(uv.x, 1.0f - uv.y); }
    static float hwG(float x) { return exp(-x * x); }
    static float hwBox(float2 p, float2 b, float r) {
        float2 d = abs(p) - b + r;
        return length(max(d, 0.0f)) + min(max(d.x, d.y), 0.0f) - r;
    }
    static float hwSmin(float a, float b, float k) {
        float h = saturate(0.5f + 0.5f * (b - a) / k);
        return mix(b, a, h) - k * h * (1.0f - h);
    }
    /// A lamp: its filament, and the faint halo a wet night puts round it.
    static float3 hwLamp(float2 p, float2 at, float r, float3 c, float power) {
        float2 d = p - at;
        float d2 = dot(d, d) / (r * r);
        return c * power * (exp(-d2) + 0.012f / (1.0f + d2 * 0.08f));
    }
    /// Rain in the air, which shows only where a light is behind it.
    static float hwRain(float2 p, float t) {
        // 130 to the picture's height: at 300 the streaks were finer than its pixels, and came out as a mesh of blocks.
        float n = noise(float2(p.x * 130.0f + p.y * 26.0f, p.y * 9.0f + t * 8.0f));
        n *= n;
        return n * n * 4.0f;
    }
    /// A car from the side. q: x along it (front at +0.5), y up from the road, in car lengths.
    static void hwCar(thread float3& col, float2 q, float kind, float seed, float L, float brake, float2 p, float t, constant HighwayUniforms& u) {
        float3 tail = u.colors[1].rgb, lampc = u.colors[2].rgb;
        // Halogen or LED: every other car's lamps are the colder kind.
        float3 head = u.colors[0].rgb * (fract(seed * 7.3f) < 0.5f ? float3(1.0f, 0.86f, 0.66f) : float3(0.86f, 0.93f, 1.0f));
        float glow = u.size.z;
        float wet = 0.4f + 0.6f * noise(float2(p.x * 40.0f, p.y * 300.0f));
        // A saloon's cab sits in the middle and slopes at both ends; an estate's runs to the back; a van is a box.
        float roof = kind < 0.5f ? 0.225f : kind < 1.5f ? 0.235f : 0.27f;
        float mid = kind < 0.5f ? -0.05f : kind < 1.5f ? -0.12f : -0.06f;
        float foot = kind < 0.5f ? 0.27f : kind < 1.5f ? 0.33f : 0.42f;
        float slope = kind < 1.5f ? 0.6f : 0.12f, tall = kind < 1.5f ? 0.07f : 0.1f;
        float body = hwBox(q - float2(0.0f, 0.11f), float2(0.5f, 0.07f), 0.05f);
        float cab = hwBox(q - float2(mid, roof), float2(max(0.05f, foot - (q.y - 0.17f) * slope), tall), 0.05f);
        float d = hwSmin(body, cab, 0.05f);
        float wr = min(length(q - float2(0.31f, 0.058f)), length(q - float2(-0.31f, 0.058f)));
        if (q.y < 0.0f) {
            // What the wet road gives back: the lamps as streaks, the car as a darker patch.
            col *= mix(1.0f, 0.45f, exp(q.y * 9.0f) * step(abs(q.x), 0.5f));
            col += head * (1.6f * glow * hwG((q.x - 0.487f) / 0.03f) * exp(q.y * 4.5f) * wet);
            col += tail * (0.5f * glow * brake * hwG((q.x + 0.49f) / 0.03f) * exp(q.y * 4.5f) * wet);
        }
        if (d < 0.0f || wr < 0.058f) {
            float3 paint = seed < 0.3f ? float3(0.5f, 0.52f, 0.55f) : seed < 0.5f ? float3(0.05f, 0.08f, 0.22f)
                : seed < 0.7f ? float3(0.45f, 0.05f, 0.04f) : seed < 0.85f ? float3(0.7f, 0.7f, 0.68f) : float3(0.04f);
            float3 c = paint * (0.03f + 0.5f * L);
            // The lamps overhead run along the roof and along the crease under the windows.
            c += lampc * L * (0.45f * smoothstep(-0.035f, -0.006f, d) * smoothstep(0.12f, 0.2f, q.y) + 0.3f * hwG((q.y - 0.168f) / 0.006f));
            float win = hwBox(q - float2(mid, roof + 0.01f), float2(max(0.03f, foot - 0.05f - (q.y - 0.19f) * slope), tall - 0.025f), 0.025f);
            if (win < 0.0f && abs(q.x - mid - 0.02f) > 0.012f && kind < 1.5f) c = float3(0.006f, 0.008f, 0.012f) + lampc * L * 0.1f * smoothstep(0.2f, 0.28f, q.y);
            if (win < 0.0f && kind > 1.5f && q.x > 0.2f) c = float3(0.006f, 0.008f, 0.012f) + lampc * L * 0.1f * smoothstep(0.2f, 0.3f, q.y);
            if (wr < 0.072f && q.y < 0.11f) c *= 0.25f;
            if (wr < 0.058f) c = float3(0.004f) + float3(0.05f) * (0.2f + L) * (1.0f - smoothstep(0.03f, 0.036f, wr)) * smoothstep(0.012f, 0.017f, wr);
            col = c;
        }
        col += hwLamp(q, float2(0.487f, 0.135f), 0.016f, head, 20.0f * glow);
        col += hwLamp(q, float2(-0.49f, 0.15f), 0.015f, tail, 8.0f * glow * brake);
        // Its beam through the rain, and the road ahead of it.
        float f = q.x - 0.5f;
        if (f > 0.0f) {
            float w = 0.035f + f * 0.17f;
            col += head * (glow * hwG((q.y - 0.125f + f * 0.05f) / w) * exp(-f * 1.4f) * (0.06f / w) * (0.7f + 0.3f * hwRain(p, t)));
            col += head * (0.5f * glow * hwG((f - 0.7f) / 0.6f) * (1.0f - smoothstep(0.0f, 0.07f, abs(q.y))) * wet);
        } else if (q.x < -0.5f) {
            // And the spray it throws up behind, lit by whatever is near.
            float spray = hwG((q.y - 0.06f) / 0.08f) * exp((q.x + 0.5f) * 2.4f) * (0.5f + 0.5f * noise(float2(p.x * 30.0f - t * 3.0f, p.y * 60.0f)));
            col += (lampc * L * 0.05f + tail * 0.06f * brake) * (spray * glow);
        }
    }
    /// A lorry: a pale box, a cab, and its marker lamps.
    static void hwLorry(thread float3& col, float2 q, float L, float brake, float2 p, float t, constant HighwayUniforms& u) {
        float3 head = u.colors[0].rgb, tail = u.colors[1].rgb, lampc = u.colors[2].rgb, amber = u.colors[3].rgb;
        float glow = u.size.z;
        float box = hwBox(q - float2(-0.09f, 0.2f), float2(0.4f, 0.15f), 0.01f), cab = hwBox(q - float2(0.41f, 0.15f), float2(0.09f, 0.11f), 0.03f);
        float wr = min(min(length(q - float2(0.38f, 0.03f)), length(q - float2(-0.3f, 0.03f))), length(q - float2(-0.4f, 0.03f)));
        float wet = 0.4f + 0.6f * noise(float2(p.x * 40.0f, p.y * 300.0f));
        if (q.y < 0.0f) {
            col *= mix(1.0f, 0.45f, exp(q.y * 9.0f) * step(abs(q.x), 0.5f));
            col += head * (0.9f * glow * hwG((q.x - 0.497f) / 0.02f) * exp(q.y * 7.0f) * wet);
        }
        if (box < 0.0f) col = float3(0.5f, 0.5f, 0.48f) * (0.02f + 0.45f * L) + lampc * L * 0.3f * smoothstep(-0.03f, -0.005f, box) * step(0.3f, q.y);
        if (cab < 0.0f) col = float3(0.25f, 0.04f, 0.03f) * (0.03f + 0.5f * L);
        if (cab < 0.0f && q.y > 0.17f && q.x > 0.42f) col = float3(0.006f, 0.008f, 0.012f) + lampc * L * 0.08f;
        if (wr < 0.03f) col = float3(0.004f);
        col += hwLamp(q, float2(0.497f, 0.09f), 0.009f, head, 20.0f * glow) + hwLamp(q, float2(-0.49f, 0.09f), 0.008f, tail, 8.0f * glow * brake);
        for (int k = 0; k < 4; k++) col += hwLamp(q, float2(-0.42f + float(k) * 0.22f, 0.058f), 0.004f, amber, 9.0f * glow);
        float f = q.x - 0.5f;
        if (f > 0.0f) {
            float w = 0.02f + f * 0.17f;
            col += head * (glow * hwG((q.y - 0.08f + f * 0.03f) / w) * exp(-f * 3.0f) * (0.025f / w) * (0.7f + 0.3f * hwRain(p, t)));
        } else if (q.x < -0.5f) {
            float spray = hwG((q.y - 0.08f) / 0.1f) * exp((q.x + 0.5f) * 4.0f) * (0.5f + 0.5f * noise(float2(p.x * 30.0f - t * 3.0f, p.y * 60.0f)));
            col += (lampc * L * 0.07f + tail * 0.06f * brake) * (spray * glow);
        }
    }

    fragment float4 floeHighwayFragment(Vertex in [[stage_in]], constant HighwayUniforms& u [[buffer(0)]]) {
        float aspect = u.size.x / max(u.size.y, 1.0f);
        float2 p = float2(in.uv.x * aspect, in.uv.y);
        float t = u.motion.x, level = u.motion.y, brake = u.motion.z, beacon = u.motion.w, glow = u.size.z;
        float3 head = u.colors[0].rgb, tail = u.colors[1].rgb, lampc = u.colors[2].rgb;
        // The horizon, the road's near and far edge, its middle, and the lamps' spacing.
        const float hz = 0.56f, near = 0.392f, far = 0.505f, median = 0.452f, gap = 0.52f;
        float over = max(p.y - hz, 0.0f);
        // The sky, the town's glow on it, and low cloud that takes the glow.
        // All of it faint: the gamma at the end lifts 0.02 of light to a quarter of the way to white,
        // and what the sky takes of the frame's light the lamps can't have.
        float3 col = float3(0.0015f, 0.002f, 0.004f) + lampc * (0.006f * glow * exp(-over * 7.0f));
        col += lampc * (0.007f * glow * fbm3(float2(p.x * 1.4f + t * 0.012f, p.y * 5.0f)) * exp(-over * 3.5f));
        // The town beyond the road, some of its windows lit.
        float bx = floor(p.x * 24.0f), roofline = hz + 0.01f + 0.055f * hash21(float2(bx, 3.1f)) * hash21(float2(bx, 0.7f));
        if (p.y < roofline) {
            col = float3(0.003f, 0.004f, 0.006f);
            float2 w = float2(p.x * 170.0f, p.y * 230.0f), wi = floor(w), wf = w - wi - 0.5f;
            col += mix(lampc, head, hash21(wi.yx + 5.0f)) * (0.5f * glow * step(0.88f, hash21(wi + bx)) * step(abs(wf.x), 0.28f) * step(abs(wf.y), 0.3f));
        }
        // A hoarding over the roofs, in the cover's own colours.
        // It stands between two of the road's lamps, 0.39 along: under one, it was a box in the lamp's glare.
        float2 hd = p - float2(0.39f, 0.66f);
        if ((abs(hd.x - 0.05f) < 0.0015f || abs(hd.x + 0.05f) < 0.0015f) && p.y > hz && hd.y < 0.0f) col = float3(0.004f);
        float board = hwBox(hd, float2(0.085f, 0.036f), 0.003f);
        if (board < 0.0f) {
            // A poster in two broad bands of the cover's colours, inside a pale frame, lit by its own lamps from below.
            float3 face = hd.x + hd.y * 0.9f < -0.012f ? u.colors[4].rgb : u.colors[5].rgb;
            face = board > -0.0045f ? head * 0.5f : face;
            col = face * (glow * (1.5f + 1.3f * (1.0f - smoothstep(-0.036f, 0.036f, hd.y))));
        }
        col += hwLamp(p, float2(0.39f - 0.05f, 0.617f), 0.0022f, head, 4.0f * glow) + hwLamp(p, float2(0.39f + 0.05f, 0.617f), 0.0022f, head, 4.0f * glow);
        // Masts, with the red lamps that keep the beat.
        for (int m = 0; m < 3; m++) {
            float mx = aspect * (0.16f + 0.3f * float(m)) + 0.03f * float(m), top = 0.7f + 0.035f * float(m == 1);
            if (abs(p.x - mx) < 0.0009f && p.y > hz && p.y < top) col = float3(0.004f);
            col += hwLamp(p, float2(mx, top), 0.0024f, tail, 7.0f * glow * beacon) + hwLamp(p, float2(mx, 0.5f * (top + hz) + 0.02f), 0.0016f, tail, 1.5f * glow);
        }
        if (p.y < hz) col = float3(0.0025f, 0.003f, 0.004f);
        float xn = floor((p.x - 0.13f) / gap + 0.5f) * gap + 0.13f;
        float L = hwG((p.x - xn) / 0.17f) * level;
        if (p.y < far && p.y > near) {
            float wet = 0.55f + 0.45f * noise(float2(p.x * 50.0f, p.y * 400.0f));
            col = float3(0.003f, 0.0035f, 0.0045f) + lampc * (0.03f * L * wet);
            float lanes = min(abs(p.y - 0.4275f), abs(p.y - 0.4775f)), edges = min(abs(p.y - 0.3975f), abs(p.y - 0.501f));
            col += float3(0.05f, 0.05f, 0.045f) * ((0.2f + L) * (1.0f - smoothstep(0.0004f, 0.0012f, lanes)) * step(fract(p.x * 7.0f), 0.4f));
            col += float3(0.04f) * ((0.2f + L) * (1.0f - smoothstep(0.0004f, 0.0012f, edges)));
            if (abs(p.y - median) < 0.004f) col = float3(0.012f) + lampc * 0.05f * L;
        }
        if (p.y <= near) {
            col = float3(0.003f, 0.0035f, 0.004f);
            if (p.y > 0.386f) col = float3(0.012f) + lampc * 0.04f * L;
            if (p.y < 0.3f) {
                // Our side of it: wet ground with the road's lamps in it, brightest where it has pooled.
                col = float3(0.004f, 0.005f, 0.007f);
                float pooled = 0.35f + 0.65f * smoothstep(0.35f, 0.65f, noise(float2(p.x * 3.0f, p.y * 14.0f)));
                float streak = hwG((p.x - xn - 0.014f) / 0.02f) * (1.0f - smoothstep(0.02f, 0.3f, p.y)) * (0.35f + 0.65f * noise(float2(p.x * 28.0f, p.y * 240.0f)));
                col += lampc * (0.7f * glow * streak * pooled * level);
            }
        }
        if (abs(p.x - xn) < 0.0014f && p.y > median && p.y < 0.625f) col = float3(0.008f) + lampc * 0.03f;
        float2 lamp = float2(xn + 0.014f, 0.622f);
        if (abs(p.y - 0.625f) < 0.0012f && p.x > xn && p.x < lamp.x) col = float3(0.01f);
        float below = lamp.y - p.y;
        if (below > 0.0f && below < 0.24f) {
            // The rain is what shows the lamp's light on its way down.
            float w = 0.01f + below * 0.34f;
            // By the root of the glow setting: at 200% the cone filled to the text limit and swallowed the lamp at its head.
            // And nearly smooth: from this far off a lamp's rain is a glow, not streaks, which came out as blocks.
            col += lampc * (sqrt(glow) * hwG((p.x - lamp.x) / w) * exp(-below * 8.0f) * (0.008f / w) * (0.88f + 0.12f * hwRain(p, t)) * level);
        }
        for (int i = 0; i < 10; i++) {
            float4 c = u.cars[i];
            float foot = c.y < 0.5f ? 0.404f : c.y < 1.5f ? 0.428f : c.y < 2.5f ? 0.462f : 0.482f;
            float scale = c.y < 0.5f ? 1.0f : c.y < 1.5f ? 0.92f : c.y < 2.5f ? 0.8f : 0.74f, dir = c.y < 1.5f ? 1.0f : -1.0f;
            float len = (c.z > 2.5f ? 0.2f : c.z > 1.5f ? 0.115f : 0.105f) * scale;
            float2 q = (p - float2(c.x, foot)) / len;
            q.x *= dir;
            if (abs(q.x) > 2.8f || q.y > 0.9f || q.y < -0.7f) continue;
            float Lc = hwG((c.x - (floor((c.x - 0.13f) / gap + 0.5f) * gap + 0.13f)) / 0.17f) * level;
            if (c.z > 2.5f) hwLorry(col, q, Lc, brake, p, t, u);
            else hwCar(col, q, c.z, c.w, Lc, brake, p, t, u);
        }
        // The lantern itself: a bright head, and the ball of lit rain round it that says "lamp" from a distance.
        col += hwLamp(p, lamp, 0.006f, lampc, 18.0f * glow * level);
        float2 ball = (p - lamp) / 0.03f;
        col += lampc * (0.4f * sqrt(glow) * level * exp(-dot(ball, ball)));
        return float4(col, 1.0f);
    }

    /// Out of focus as a lens puts it: every point of the picture spread over a disc.
    fragment float4 floeDefocusFragment(Vertex in [[stage_in]], constant DefocusUniforms& u [[buffer(0)]], texture2d<float> picture [[texture(0)]]) {
        float2 uv = hwTex(in.uv);
        // The taps are never turned per pixel to hide their gaps: that drew a mesh round every lamp.
        float turn = 0.0f;
        float3 sum = float3(0.0f);
        float taps = u.spread.z, total = 0.0f;
        for (int i = 0; i < 64; i++) {
            float fi = float(i) + 0.5f;
            if (fi > taps) break;
            float a = fi * 2.39996f + turn, r = sqrt(fi / taps) * u.spread.x;
            // The glow wet glass spreads has no rim. As an even disc it drew a ring round each lamp.
            float weight = mix(1.0f, 1.0f - smoothstep(0.55f, 1.0f, fi / taps), u.shape.x);
            total += weight;
            // From the picture at half its size where it has one (`spread.w`), so each tap takes in
            // the ground between it and the next: read at full size, a tap is a point, and a lamp
            // or a streak of rain between two taps was simply missed.
            sum += picture.sample(hwSampler, uv + float2(cos(a) * r / u.spread.y, sin(a) * r), level(u.spread.w)).rgb * weight;
        }
        return float4(sum / total, 1.0f);
    }

    fragment half4 floeHighwayPaneFragment(Vertex in [[stage_in]], constant RainPaneUniforms& u [[buffer(0)]], texture2d<float> sharp [[texture(0)]],
                                           texture2d<float> soft [[texture(1)]], texture2d<float> bloom [[texture(2)]]) {
        float aspect = u.size.x / max(u.size.y, 1.0f);
        float2 st = hwTex(in.uv), uv = float2(in.uv.x * aspect, in.uv.y + u.motion.w);
        float phase = u.motion.y, amount = u.motion.z;
        float3 a = rainRunning(uv, 2.2f, phase, 0.0f, amount);
        float3 b = rainRunning(uv * 1.3f + 3.7f, 3.3f, phase * 1.4f, 11.0f, amount);
        float3 s1 = rainSitting(uv, 27.0f, u.motion.x, amount), s2 = rainSitting(uv + 5.3f, 13.0f, u.motion.x, amount);
        float3 k = rainStruck(uv, u);
        // The drops are Rain's and no finer: a third layer of droplets a pixel or two across
        // stood one to a cell and read as a grid of dots over everything lit.
        float2 off = a.xy + b.xy + s1.xy * 0.6f + s2.xy * 0.7f + k.xy;
        float clear = saturate(max(max(a.z, b.z), max(max(s1.z, s2.z), k.z)));
        // The blur setting, as in Rain, is the mist: at 0 the pane is all but clear.
        float mistiness = u.light.z;
        float drops = mistiness < 1.0f ? mix(1.25f, 1.0f, mistiness) : mix(1.0f, 0.4f, mistiness - 1.0f);
        // Nothing bends the street but the drops. A sheet of water sliding down the pane was tried,
        // and it made the road's straight edges sway (the owner's call, 2026-11-29: "get rid of it").
        float2 q = st;
        float3 mist = soft.sample(hwSampler, q).rgb * 0.85f + bloom.sample(hwSampler, q).rgb * (0.06f + 0.16f * mistiness);
        // Light runs up and down wet glass.
        float3 streak = float3(0.0f);
        for (int i = 1; i <= 3; i++) {
            float f = float(i) * 0.04f;
            streak += bloom.sample(hwSampler, q + float2(0.0f, f)).rgb + bloom.sample(hwSampler, q - float2(0.0f, f)).rgb;
        }
        mist += streak * 0.033f;
        // A drop is a small lens: the street sharp, upside down and wide, its colours a little apart.
        float2 r = float2(off.x / aspect, -off.y) * (0.2f * drops);
        // Read from the picture at less than half its size: a drop packs a fifth of the street into
        // itself, and at full size the lamps in it came and went from pixel to pixel as coloured specks.
        float3 lens = float3(sharp.sample(hwSampler, st - r * 0.96f, level(1.2f)).r, sharp.sample(hwSampler, st - r, level(1.2f)).g,
                             sharp.sample(hwSampler, st - r * 1.04f, level(1.2f)).b);
        float3 around = bloom.sample(hwSampler, st).rgb;
        float3 col = mix(mist, lens * 1.15f + around * 0.12f, smoothstep(0.3f, 0.9f, clear) * min(1.0f, drops));
        col *= 1.0f - 0.35f * drops * smoothstep(0.6f, 1.0f, saturate(length(off))) * clear;
        float glint = pow(saturate(dot(off, float2(0.5f, 0.86f))), 5.0f) * clear * drops;
        col += glint * (float3(0.03f) + around * 1.6f) * (1.0f + 1.5f * u.light.x);
        // Lightning, as in Rain, and held lower: here small lamps may pass the text limit, a lit sky may not.
        col += u.light.y * (glint * 1.5f + float3(0.1f, 0.115f, 0.15f) * smoothstep(-0.2f, 1.1f, in.uv.y) * (0.25f + 0.75f * (1.0f - clear)));
        // A film's shoulder and the text limit, both taken on the brightness alone, and the colour
        // fitted to what is left: a lamp keeps its colour as it rolls off. Taken channel by channel
        // a sodium lamp went white, and limited afterwards it went grey in an orange halo.
        const float3 luma = float3(0.2126f, 0.7152f, 0.0722f);
        col *= 2.6f;
        float y = max(dot(col, luma), 0.0001f);
        float shown = pow(saturate((y * (2.51f * y + 0.03f)) / (y * (2.43f * y + 0.59f) + 0.14f)), 1.0f / 2.2f);
        // A lamp is small, so it may go brighter than text allows a whole frame to, as Beams' cores do.
        // How much light there is all round says which it is: a lamp stands in the dark, a lit sky doesn't.
        float wide = dot(around, luma) * 2.6f;
        wide = pow(saturate((wide * (2.51f * wide + 0.03f)) / (wide * (2.43f * wide + 0.59f) + 0.14f)), 1.0f / 2.2f);
        // And so does anything much brighter than what is round it, however lit that is: a lamp at
        // the head of its own cone was being held to the cone's level, and the lantern vanished into it.
        float limit = max(mix(0.92f, 0.62f, smoothstep(0.5f, 0.85f, wide)), mix(0.62f, 0.92f, smoothstep(0.04f, 0.2f, shown - wide)));
        // A long shoulder under the limit, 0.34 of it: with a short one, at a high glow setting
        // everything lit sat at the limit together, and a lamp's ball of light was a flat disc.
        float knee = limit - 0.34f;
        if (shown > knee) shown = knee + 0.34f * (1.0f - exp2((knee - shown) / 0.34f * 1.442695f));
        float2 v = in.uv - 0.5f;
        float target = pow(shown, 2.2f) * (1.0f - dot(v, v) * 0.7f);
        col *= target / y;
        // Where that asks for more red than there is, the colour pales toward white at the same brightness.
        float most = max(col.r, max(col.g, col.b));
        if (most > 1.0f) col = target + (col - target) * ((1.0f - target) / (most - target));
        half3 color = half3(pow(saturate(col), float3(1.0f / 2.2f)));
        return half4(min(color, 1.0h) * 0.92h + dither(in.position.xy), 1.0h); // opaque, as Rain is
    }
    """#
    /// Sand on a square plate that the song shakes (see `ChladniPlate`). The
    /// grains are simulated here, one thread to a grain: each is thrown about
    /// as hard as the plate moves under it and nudged down the slope of that
    /// motion, which is what a tilted, jumping surface does to a grain, so it
    /// ends on a line where the plate is still. Then they are drawn as points
    /// of light into a picture that keeps a moment of the last frames, so a
    /// grain in flight leaves a short streak, and that picture is laid over
    /// the dark plate with the glow a little sand gives off.
    private static let sand = #"""
    // modes: per tone four figures: p, q, how far it swings, a spare.
    // plate: aspect, the plate's half side, the motion with no figure, how hard it shakes.
    // motion: a grain's pace, the still band, the plate's jump, the step in sixtieths.
    // state: grains, the step's floor, momentum, tension.
    // accents: bass flex, snare, high wash, release.
    struct SandUniforms { float4 modes[16]; float4 plate; float4 motion; float4 state; float4 accents; };
    // colors: three sands and the pale one. grain: size in pixels, the light left this frame, loudness, hats.
    // frame: width, height, frame count, aspect. light: glow, blur, melody, harmony.
    struct SandLook { float4 colors[4]; float4 grain; float4 frame; float4 light; };
    // x from -1 to 1 across the window whatever its shape, so a resize moves no grain.
    struct Grain { float2 position; float heat; uint random; };

    static uint sandNext(uint s) { s ^= s << 13; s ^= s >> 17; s ^= s << 5; return s; }
    static float sandUnit(uint s) { return float(s >> 8) * (1.0f / 16777216.0f); }
    /// The same number for a grain in every frame: which sand it is, how lazy.
    static float sandSeed(uint id) {
        uint n = id * 747796405u + 2891336453u;
        n = ((n >> ((n >> 28) + 4u)) ^ n) * 277803737u;
        return sandUnit(n ^ (n >> 22));
    }
    // The same heavy, ordinary and fine grains across frames and resizes.
    // Don't tie weight to the grain's starting colour or add a particle buffer.
    static float sandMobility(float seed) {
        float kind = fract(seed * 47.0f);
        return kind < 0.3f ? 0.68f : (kind < 0.8f ? 1.0f : 1.35f);
    }

    kernel void floeSandStep(device Grain* grains [[buffer(0)]], constant SandUniforms& u [[buffer(1)]],
                             uint id [[thread_position_in_grid]]) {
        if (id >= uint(u.state.x)) return;
        Grain g = grains[id];
        float aspect = u.plate.x, side = u.plate.y;
        float seed = sandSeed(id), mobility = sandMobility(seed);
        float2 pos = float2(g.position.x * aspect, g.position.y);
        uint s = g.random;
        s = sandNext(s); float r1 = sandUnit(s);
        s = sandNext(s); float r2 = sandUnit(s);

        // cos and sin of every whole number of waves, each from the one before.
        float2 turn = pos * (M_PI_F / side);
        float2 c1 = cos(turn), s1 = sin(turn);
        float2 c[16], w[16];
        c[0] = float2(1.0f); w[0] = float2(0.0f);
        for (int n = 1; n < 16; n++) {
            c[n] = c[n - 1] * c1 - w[n - 1] * s1;
            w[n] = w[n - 1] * c1 + c[n - 1] * s1;
        }
        // The plate's motion under the grain, squared and summed over the tones
        // (two tones of different pitch never cancel), and which way it falls.
        float moving = 0.0f;
        float2 slope = float2(0.0f);
        for (int tone = 0; tone < 4; tone++) {
            float a = 0.0f;
            float2 da = float2(0.0f);
            for (int i = 0; i < 4; i++) {
                float4 mode = u.modes[tone * 4 + i];
                int p = int(mode.x), q = int(mode.y);
                a += mode.z * (c[p].x * c[q].y + c[q].x * c[p].y);
                da -= mode.z * float2(mode.x * w[p].x * c[q].y + mode.y * w[q].x * c[p].y,
                                      mode.y * c[p].x * w[q].y + mode.x * c[q].x * w[p].y);
            }
            moving += a * a;
            slope += 2.0f * a * da;
        }
        slope *= M_PI_F / side;

        float rest = u.plate.z, drive = u.plate.w, k = u.motion.w;
        float level = sqrt(moving + rest);
        // Below what it takes to lift a grain the grain lies still. Each has its
        // own idea of that, so a line of sand has a width, as a ridge of it has.
        float lane = u.motion.y * (0.35f + 0.65f * seed);
        float above = max(level - lane, 0.0f);
        float2 fall = slope * (0.5f / max(level, 0.03f));
        float2 move = -(u.motion.x * k * above * mobility) * fall / (dot(fall, fall) + u.state.y);
        float2 radial = pos / side;
        float radius = length(radial);
        move += radial * (k * (u.accents.x * (1.0f - 0.65f * radius)
                                + 0.024f * u.accents.w * mobility / max(0.18f, radius)));
        float far = length(move), most = 0.05f * k;
        if (far > most) move *= most / far;
        // Thrown as far as the figure moves under it: wide of the lines a grain is flung
        // about and lands anywhere, on them it only trembles with whatever has no figure.
        // Flung less, sand went to the nearest point of each new figure and no further, and
        // after a few figures it lay in a few heaps where their lines had happened to cross.
        // A snare loosens a narrow travelling band, not the whole plate.
        // A cymbal tail lofts the fine grains well after its initial glint.
        float ring = saturate(1.0f - 4.0f * abs(radius - (1.0f - u.accents.y)));
        float scatter = 0.018f * ring * u.accents.y;
        float wash = u.accents.z * max(0.0f, mobility - 1.0f) * 0.016f;
        float tremble = 0.0022f * u.state.w * mobility;
        float toss = (drive * (0.004f * above + 0.03f * min(moving, 2.0f) + wash + tremble)
                      + (u.motion.z + scatter) * (0.3f + 0.7f * r2)) * k;
        float angle = r1 * (2.0f * M_PI_F);
        float2 flung = float2(cos(angle), sin(angle)) * (toss * mobility * mobility);
        // After a pause the sand's time runs out. A grain's way to its line is cut by
        // the share of the pace that is left, its hopping by the root of that, as a
        // random walk's reach goes with the root of its time. Cut alike, the pull won
        // and every line drew in to a hair within half a second (mean luma 0.072 to 0.023).
        float pace = u.state.z;
        float speed = length(move + flung);
        move = move * pace + flung * sqrt(pace);
        pos += move;
        // Sand that leaves the plate is gone; as much again is sprinkled on.
        if (abs(pos.x) > aspect + 0.04f || abs(pos.y) > 1.04f) {
            s = sandNext(s); pos.x = (sandUnit(s) * 2.0f - 1.0f) * aspect;
            s = sandNext(s); pos.y = sandUnit(s) * 2.0f - 1.0f;
        }
        // A grain keeps the glow it had as its time stops, so a paused plate looks like a playing one.
        g.heat += (speed / max(k, 0.01f) - g.heat) * (1.0f - pow(0.82f, k * pace));
        g.position = float2(pos.x / aspect, pos.y);
        g.random = s;
        grains[id] = g;
    }

    struct PhysicalMode { float4 shape; float4 response; };
    struct PhysicalWave { PhysicalMode modes[3]; float4 drive; };
    struct PhysicalUniforms { PhysicalWave waves[6]; float4 plate; float4 state; float4 contacts; };

    static float2 physicalCell(float2 position, constant PhysicalUniforms& u) {
        float2 offset = position * u.plate.xy;
        float2 rotated = u.contacts.z * offset + u.contacts.w * float2(-offset.y, offset.x);
        return (rotated * M_SQRT1_2_F + 1.0f) * (0.5f * u.contacts.x) - 0.5f;
    }

    kernel void floePhysicalDensity(const device Grain* grains [[buffer(0)]], constant PhysicalUniforms& u [[buffer(1)]],
                                    device atomic_uint* density [[buffer(3)]], uint id [[thread_position_in_grid]]) {
        float2 point = physicalCell(grains[id].position, u);
        uint side = uint(u.contacts.x), cell = uint(point.x) + side * uint(point.y);
        float2 weight = fract(point);
        uint4 amount = uint4(round(256.0f * float4(1.0f - weight.x, weight.x, 1.0f - weight.x, weight.x)
                                   * float4(1.0f - weight.y, 1.0f - weight.y, weight.y, weight.y)));
        atomic_fetch_add_explicit(&density[cell], amount.x, memory_order_relaxed);
        atomic_fetch_add_explicit(&density[cell + 1], amount.y, memory_order_relaxed);
        atomic_fetch_add_explicit(&density[cell + side], amount.z, memory_order_relaxed);
        atomic_fetch_add_explicit(&density[cell + side + 1], amount.w, memory_order_relaxed);
    }

    static float2 physicalPressure(float2 position, constant PhysicalUniforms& u, const device uint* density) {
        float2 point = physicalCell(position, u);
        uint side = uint(u.contacts.x), cell = uint(point.x) + side * uint(point.y);
        float2 weight = fract(point);
        float2 push = 0.0f;
        float packed = 0.0f;
        for (uint row = 0; row < 2; row++) {
            for (uint column = 0; column < 2; column++) {
                uint index = cell + row * side + column;
                float portion = (column ? weight.x : 1.0f - weight.x) * (row ? weight.y : 1.0f - weight.y);
                packed += portion * float(density[index]);
                push += portion * (float2(density[index - 1], density[index - side])
                                 - float2(density[index + 1], density[index + side]));
            }
        }
        push = u.contacts.y * (u.contacts.z * push + u.contacts.w * float2(push.y, -push.x));
        float crowd = smoothstep(3.0f, 8.0f, packed * u.contacts.y);
        float2 wall = sign(position) * smoothstep(0.94f, 1.0f, abs(position));
        return crowd * push / (length(push) + 2.0f) - 1.25f * wall;
    }

    kernel void floePhysicalStep(device Grain* grains [[buffer(0)]], constant PhysicalUniforms& u [[buffer(1)]],
                                 device half4* flights [[buffer(2)]], const device uint* density [[buffer(3)]],
                                 uint id [[thread_position_in_grid]]) {
        if (id >= uint(u.state.x)) return;
        Grain grain = grains[id];
        float4 flight = id < uint(u.state.w) ? float4(flights[id]) : float4(0.0f);
        float2 location = (grain.position * u.plate.xy + 1.0f) * (0.5f * M_PI_F);
        float gravity = u.plate.w;
        float acceleration2 = 0.0f, velocity2 = 0.0f;
        float2 slope = 0.0f;
        float2 amplitudes[6];
        for (int tone = 0; tone < 6; tone++) {
            float4 drive = u.waves[tone].drive;
            if (drive.w == 0.0f) continue;
            float2 amplitude = 0.0f, horizontal = 0.0f, vertical = 0.0f;
            for (int index = 0; index < 3; index++) {
                PhysicalMode mode = u.waves[tone].modes[index];
                float4 cosines;
                float4 sines = sincos(location.xyxy * mode.shape.xyyx, cosines);
                float2 weights = mode.shape.zw;
                amplitude += mode.response.xy * dot(sines.xz * sines.yw, weights);
                horizontal += mode.response.xy * dot(cosines.xz * sines.yw * mode.shape.xy, weights);
                vertical += mode.response.xy * dot(sines.xz * cosines.yw * mode.shape.yx, weights);
            }
            float2 phasor = (amplitude * drive.x + float2(-amplitude.y, amplitude.x) * drive.y) * u.state.z;
            amplitudes[tone] = phasor;
            float power = dot(phasor, phasor);
            acceleration2 += power;
            velocity2 += power * drive.z * drive.z;
            slope += float2(dot(horizontal, amplitude), dot(vertical, amplitude))
                     * (dot(drive.xy, drive.xy) * u.state.z * u.state.z * drive.z * drive.z);
            for (int other = 0; other < tone; other++) {
                float4 previous = u.waves[other].drive;
                float coherence = 1.0f - abs(drive.w - previous.w) / 30.0f;
                if (previous.w == 0.0f || coherence <= 0.0f) continue;
                float beat = 2.0f * coherence * dot(phasor, amplitudes[other]);
                acceleration2 += beat;
                velocity2 += beat * drive.z * previous.z;
            }
        }
        float lift = saturate(1.0f - gravity * gravity / max(acceleration2, 0.001f));
        float launch = min(0.24f, sqrt(max(0.0f, velocity2 * lift)));
        float2 drift = -slope * (M_PI_F / u.plate.z);
        drift *= 0.45f / (length(drift) + gravity * 0.12f);
        float2 distance = 0.0f;
        float remaining = u.state.y;
        uint random = grain.random;
        for (int hop = 0; hop < 8 && remaining > 0.0f; hop++) {
            if (flight.z <= 0.0f && flight.w <= 0.0f) {
                if (launch == 0.0f) { flight = 0.0f; break; }
                random = sandNext(random);
                float angle = 2.0f * M_PI_F * sandUnit(random);
                random = sandNext(random);
                float rebound = max(launch, -flight.w * 0.35f);
                flight.w = rebound * (0.65f + 0.35f * sandUnit(random));
                flight.xy = 0.38f * flight.xy + flight.w * (drift + 0.52f * float2(cos(angle), sin(angle)));
            }
            float impact = sqrt(flight.w * flight.w + 2.0f * gravity * flight.z);
            float landing = (flight.w + impact) / gravity;
            float duration = min(landing, remaining);
            distance += flight.xy * duration;
            if (duration >= landing) {
                flight.zw = float2(0.0f, -impact);
            } else {
                flight.z = max(0.0f, flight.z + duration * (flight.w - 0.5f * gravity * duration));
                flight.w -= gravity * duration;
            }
            remaining -= duration;
        }
        float contact = saturate(1.0f - flight.z / 0.0005f) * saturate(launch * 40.0f);
        float2 pressure = physicalPressure(grain.position, u, density);
        distance += pressure * (0.48f * u.plate.z / u.contacts.x) * min(1.0f, u.state.y * 60.0f) * contact;
        float2 position = grain.position + distance * (2.0f / (u.plate.z * u.plate.xy));
        flight.xy = select(flight.xy, -0.5f * flight.xy, abs(position) > 1.0f);
        grain.position = sign(position) * min(abs(position), max(0.0f, 2.0f - abs(position)));
        grain.random = random;
        grain.heat += (min(0.009f, length(flight.xy) * 0.06f) - grain.heat) * (1.0f - exp(-u.state.y * 15.0f));
        flights[id] = half4(flight);
        grains[id] = grain;
    }

    struct SandPoint { float4 position [[position]]; float size [[point_size]]; half3 tint [[user(tint)]]; };
    struct SandInk { float4 position [[position]]; half3 tint [[user(tint)]]; };

    vertex SandPoint floeSandVertex(uint id [[vertex_id]], const device Grain* grains [[buffer(0)]],
                                    constant SandLook& u [[buffer(1)]]) {
        Grain g = grains[id];
        float seed = sandSeed(id), mobility = sandMobility(seed);
        // A grain in motion turns pale and bright, and settles back into its colour.
        float heat = saturate(g.heat * 55.0f);
        float r = length(float2(g.position.x * u.frame.w, g.position.y));
        float3 sandColor = seed < 0.4f ? u.colors[0].rgb : (seed < 0.75f ? u.colors[1].rgb : u.colors[3].rgb);
        sandColor = mix(sandColor, mix(u.colors[0].rgb, u.colors[1].rgb, smoothstep(0.2f, 1.6f, r)), 0.5f);
        // Heavy grains hold the main lines in the lead colour. The other
        // cover shades come through in the lighter, more mobile sand.
        float fine = saturate((mobility - 0.68f) * 1.5f);
        sandColor = mix(sandColor, u.colors[0].rgb, u.light.z * (1.0f - fine) * 0.65f);
        sandColor = mix(sandColor, u.colors[3].rgb, u.light.w * fine * 0.75f);
        // A hat lights mostly fine grains, a different handful each frame.
        float glint = step(fract(seed * 91.7f + u.frame.z * 0.618f), u.grain.w * 0.04f * mobility);
        float3 color = mix(sandColor, u.colors[2].rgb, max(heat * 0.85f, glint));
        float bright = (0.4f + 0.6f * u.grain.z) * (0.5f + 0.5f * fract(seed * 7.3f)) + heat * 1.2f + glint * 3.0f;
        SandPoint out;
        out.position = float4(g.position, 0.0f, 1.0f);
        out.size = max(1.0f, u.grain.x * (1.3f - 0.4f * mobility + 0.3f * fract(seed * 3.1f) + heat * 0.7f + glint * 1.6f));
        out.tint = half3(color * (0.6f * bright * u.grain.y));
        return out;
    }

    fragment half4 floeSandGrainFragment(SandInk in [[stage_in]], float2 at [[point_coord]]) {
        float d = length(at - 0.5f);
        return half4(in.tint * half(smoothstep(0.5f, 0.15f, d)), 1.0h);
    }

    /// Drawn with the blend colour as what is kept of the last frames.
    fragment half4 floeSandFadeFragment(Vertex in [[stage_in]]) { return half4(0.0h); }

    fragment half4 floeSandFragment(Vertex in [[stage_in]], constant SandLook& u [[buffer(0)]],
                                    texture2d<half> sandLight [[texture(0)]]) {
        constexpr sampler soft(filter::linear, mip_filter::linear, address::clamp_to_edge);
        float2 uv = float2(in.uv.x, 1.0f - in.uv.y);
        float2 pixel = 1.0f / u.frame.xy;
        half glow = half(u.light.x), blur = half(u.light.y);
        half soften = saturate(blur - 1.0h), crisp = saturate(1.0h - blur);
        // Blur melts the grains into their lines, by reading them from between the picture
        // and its smaller copies: every grain apart at none, half of each spread over its
        // neighbours as designed, and at the soft end a line of light with no grain left in it.
        half3 grains = sandLight.sample(soft, uv, level(0.5f * min(float(blur), 1.0f) + 1.5f * float(soften))).rgb;
        // The glow: the same light from smaller copies of the picture, four
        // taps to each so a copy's own pixels don't show as squares.
        half3 near = half3(0.0h), wide = half3(0.0h);
        for (int i = 0; i < 4; i++) {
            float2 o = float2(i & 1 ? 1.0f : -1.0f, i & 2 ? 1.0f : -1.0f);
            near += sandLight.sample(soft, uv + o * pixel * 2.0f, level(2.0f)).rgb;
            wide += sandLight.sample(soft, uv + o * pixel * 6.0f, level(3.6f)).rgb;
        }
        near *= 0.25h; wide *= 0.25h;
        // The haze has a ceiling of its own. Where sand is flung about the whole plate (a
        // loud song at full reactivity, glow and softness) it summed to a flat mean luma of
        // 0.26 on a warm cover, and the song's title stood on fog; held under 0.12 the
        // lines still glow and the plate stays dark.
        half3 haze = near * glow * (0.3h + 0.3h * soften) * (1.0h - 0.7h * crisp)
            + wide * glow * (0.45h + 0.35h * soften) * (1.0h - 0.5h * crisp);
        haze *= 0.12h / (0.12h + dot(haze, half3(0.2126h, 0.7152h, 0.0722h)));
        half3 light = grains * (0.55h + 0.45h * min(glow, 1.0h)) * (1.0h - 0.45h * soften) + haze;
        // The plate: dark metal with a little of the cover's colour, darker toward the corners.
        float2 p = float2((in.uv.x - 0.5f) * u.frame.w, in.uv.y - 0.5f) * 2.0f;
        half3 metal = half3(u.colors[0].rgb + u.colors[1].rgb) * half(0.022f * (1.0f - 0.32f * saturate(dot(p, p) * 0.3f)));
        half3 color = limitLuma(metal + light, 0.32h, 0.56h);
        return half4(color + dither(in.position.xy), 1.0h);
    }

    """#
}
