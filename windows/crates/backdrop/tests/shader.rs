//! The shaders, without a GPU: that they are valid WGSL, and that naga can
//! turn them into the HLSL Direct3D compiles, which nobody working on this can
//! run. It doesn't say that Microsoft's compiler takes that HLSL; only a
//! Windows machine can (`Renderer::new` and `Renderer::prepare` report it there).

use tint_backdrop::shader;

fn checked(source: &str) -> (naga::Module, naga::valid::ModuleInfo) {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    (module, info)
}

#[test]
fn fluid_is_valid_and_has_its_entry_points() {
    let (module, _) = checked(&shader::fluid());
    let names: Vec<&str> = module.entry_points.iter().map(|entry| entry.name.as_str()).collect();
    for name in [shader::VERTEX, shader::FLUID_FRAGMENT, shader::FLUID_FRAGMENT_SRGB] {
        assert!(names.contains(&name), "{name} is missing from {names:?}");
    }
}

#[test]
fn fluid_translates_to_hlsl() {
    let source = shader::fluid();
    let (module, info) = checked(&source);
    // wgpu's Direct3D 12 backend gives every binding a register; this stands in for it.
    let options = naga::back::hlsl::Options { fake_missing_bindings: true, ..Default::default() };
    let pipeline = naga::back::hlsl::PipelineOptions::default();
    let mut hlsl = String::new();
    naga::back::hlsl::Writer::new(&mut hlsl, &options, &pipeline).write(&module, &info, None).expect("naga must write Fluid as HLSL");
    for name in [shader::VERTEX, shader::FLUID_FRAGMENT, shader::FLUID_FRAGMENT_SRGB] {
        assert!(hlsl.contains(name), "{name} is missing from the HLSL");
    }
    // The loops were written out because of the guard wgpu compiles into each
    // (shaders/prelude.wgsl, `fbm`); this keeps one from coming back unnoticed.
    assert!(!hlsl.contains("while") && !hlsl.contains("for ("), "Fluid's HLSL should have no loops:\n{hlsl}");
    if let Some(path) = std::env::var_os("TINT_BACKDROP_HLSL") {
        std::fs::write(&path, &hlsl).expect("the HLSL must be writable where asked");
    }
}

#[test]
fn chladni_translates_its_compute_and_render_passes_to_hlsl() {
    let (module, info) = checked(&shader::chladni());
    let options = naga::back::hlsl::Options { fake_missing_bindings: true, ..Default::default() };
    let pipeline = naga::back::hlsl::PipelineOptions::default();
    let mut hlsl = String::new();
    naga::back::hlsl::Writer::new(&mut hlsl, &options, &pipeline).write(&module, &info, None).expect("naga must write Chladni as HLSL");
    for name in [shader::VERTEX, "sand_step", "sand_vertex", "sand_grain", "sand_composite", "sand_composite_srgb"] {
        assert!(hlsl.contains(name), "{name} is missing from the HLSL");
    }
}

fn hlsl(source: &str) -> String {
    let (module, info) = checked(source);
    let options = naga::back::hlsl::Options { fake_missing_bindings: true, ..Default::default() };
    let mut hlsl = String::new();
    naga::back::hlsl::Writer::new(&mut hlsl, &options, &Default::default()).write(&module, &info, None).expect("naga must write the module as HLSL");
    hlsl
}

/// Beams, Rain and Highway as the HLSL Direct3D compiles, and the things in it
/// that Microsoft's compiler is known to refuse or to take minutes over.
#[test]
fn beams_rain_and_highway_translate_to_hlsl_direct3d_can_take() {
    let modules = [
        ("beams", shader::beams(), vec![shader::HAZE_FRAGMENT, shader::BEAMS_FRAGMENT, shader::BEAMS_FRAGMENT_SRGB], 0),
        ("rain", shader::rain(), vec![shader::RAIN_FRAGMENT, shader::RAIN_FRAGMENT_SRGB], 0),
        (
            "highway",
            shader::highway(),
            vec![shader::HIGHWAY_FRAGMENT, shader::DEFOCUS_FRAGMENT, shader::HALVE_FRAGMENT, shader::HIGHWAY_PANE_FRAGMENT, shader::HIGHWAY_PANE_FRAGMENT_SRGB],
            // The ten cars and the blur's taps: a car is 150 lines, and 64 taps written out would be 64 reads.
            2,
        ),
    ];
    for (name, source, entries, loops) in modules {
        let (module, _) = checked(&source);
        let names: Vec<&str> = module.entry_points.iter().map(|entry| entry.name.as_str()).collect();
        let hlsl = hlsl(&source);
        for entry in entries.iter().chain([&shader::VERTEX]) {
            assert!(names.contains(entry), "{name}: {entry} is missing from {names:?}");
            assert!(hlsl.contains(entry), "{name}: {entry} is missing from the HLSL");
        }
        // A texture read that leaves the size to the GPU needs the picture's
        // slope at that pixel, which Direct3D won't work out inside a loop or
        // after a branch that differs from pixel to pixel (error X3570, or a
        // loop unrolled until the compiler gives up). Every read names its size.
        assert!(!hlsl.contains(".Sample("), "{name}: a texture read must say which size it reads");
        assert!(hlsl.contains(".SampleLevel(") || name == "rain", "{name} reads its textures with SampleLevel");
        for slope in ["ddx(", "ddy(", "fwidth(", "discard"] {
            assert!(!hlsl.contains(slope), "{name}: {slope} has no place in these shaders");
        }
        // naga writes every WGSL loop as `while(true)` with its own guard.
        let written = hlsl.matches("while(true)").count() + hlsl.matches("while (true)").count() + hlsl.matches("for (").count() + hlsl.matches("for(").count();
        assert_eq!(written, loops, "{name} should have {loops} loops, each with a constant bound, and has {written}");
        if let Some(folder) = std::env::var_os("TINT_BACKDROP_HLSL_DIR") {
            std::fs::write(std::path::Path::new(&folder).join(format!("{name}.hlsl")), &hlsl).expect("the HLSL must be writable where asked");
        }
        println!("{name}: {} lines of WGSL, {} of HLSL, {loops} loops", source.lines().count(), hlsl.lines().count());
    }
}

/// Every uniform block of the three kinds is read by its shader at the offsets the Rust struct has.
#[test]
fn the_three_kinds_uniforms_are_laid_out_as_their_shaders_read_them() {
    use std::mem::offset_of;
    use tint_backdrop::{BeamUniforms, DefocusUniforms, HighwayUniforms, RainPaneUniforms, RainUniforms};
    fn laid_out(source: &str, name: &str, size: usize, expected: &[(&str, usize)]) {
        let (module, _) = checked(source);
        let (_, block) = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("{name}"));
        let naga::TypeInner::Struct { members, span } = &block.inner else { panic!("{name} must be a struct") };
        assert_eq!(*span as usize, size, "{name}");
        let offsets: Vec<(&str, usize)> = members.iter().map(|member| (member.name.as_deref().unwrap(), member.offset as usize)).collect();
        assert_eq!(offsets, expected, "{name}");
    }
    laid_out(&shader::beams(), "BeamUniforms", size_of::<BeamUniforms>(), &[
        ("colors", offset_of!(BeamUniforms, colors)),
        ("motion", offset_of!(BeamUniforms, motion)),
        ("size", offset_of!(BeamUniforms, size)),
        ("haze", offset_of!(BeamUniforms, haze)),
        ("average", offset_of!(BeamUniforms, average)),
        ("heads", offset_of!(BeamUniforms, heads)),
        ("tints", offset_of!(BeamUniforms, tints)),
        ("geometry", offset_of!(BeamUniforms, geometry)),
        ("floor_heads", offset_of!(BeamUniforms, floor_heads)),
        ("floor_tints", offset_of!(BeamUniforms, floor_tints)),
    ]);
    let pane = [
        ("motion", offset_of!(RainPaneUniforms, motion)),
        ("size", offset_of!(RainPaneUniforms, size)),
        ("light", offset_of!(RainPaneUniforms, light)),
        ("kicks", offset_of!(RainPaneUniforms, kicks)),
    ];
    laid_out(&shader::rain(), "RainPaneUniforms", size_of::<RainPaneUniforms>(), &pane);
    laid_out(&shader::highway(), "RainPaneUniforms", size_of::<RainPaneUniforms>(), &pane);
    laid_out(&shader::rain(), "RainUniforms", size_of::<RainUniforms>(), &[
        ("pane", offset_of!(RainUniforms, pane)),
        ("colors", offset_of!(RainUniforms, colors)),
        ("pale", offset_of!(RainUniforms, pale)),
        ("lamps", offset_of!(RainUniforms, lamps)),
        ("tints", offset_of!(RainUniforms, tints)),
    ]);
    laid_out(&shader::highway(), "HighwayUniforms", size_of::<HighwayUniforms>(), &[
        ("colors", offset_of!(HighwayUniforms, colors)),
        ("motion", offset_of!(HighwayUniforms, motion)),
        ("size", offset_of!(HighwayUniforms, size)),
        ("cars", offset_of!(HighwayUniforms, cars)),
    ]);
    laid_out(&shader::highway(), "DefocusUniforms", size_of::<DefocusUniforms>(), &[
        ("spread", offset_of!(DefocusUniforms, spread)),
        ("shape", offset_of!(DefocusUniforms, shape)),
    ]);
}

/// The uniform block is read by the shader at the offsets the Rust struct has.
#[test]
fn the_uniforms_are_laid_out_as_the_shader_reads_them() {
    let (module, _) = checked(&shader::fluid());
    let (_, block) = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some("FluidUniforms")).expect("FluidUniforms");
    let naga::TypeInner::Struct { members, span } = &block.inner else { panic!("FluidUniforms must be a struct") };
    assert_eq!(*span as usize, size_of::<tint_backdrop::FluidUniforms>());
    let offsets: Vec<(&str, u32)> = members.iter().map(|member| (member.name.as_deref().unwrap(), member.offset)).collect();
    use std::mem::offset_of;
    use tint_backdrop::FluidUniforms as U;
    assert_eq!(
        offsets,
        [
            ("colors", offset_of!(U, colors) as u32),
            ("motion", offset_of!(U, motion) as u32),
            ("size", offset_of!(U, size) as u32),
            ("look", offset_of!(U, look) as u32),
            ("blobs", offset_of!(U, blobs) as u32),
        ]
    );
}
