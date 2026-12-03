//! The shaders, without a GPU: that they are valid WGSL, and that naga can
//! turn them into the HLSL Direct3D compiles, which nobody working on this can
//! run. It doesn't say that Microsoft's compiler takes that HLSL; only a
//! Windows machine can (`Renderer::new` reports it there).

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

#[test]
fn the_stage_and_weather_scenes_translate_to_direct3d() {
    let (module, info) = checked(&shader::scenes());
    let options = naga::back::hlsl::Options { fake_missing_bindings: true, ..Default::default() };
    let mut hlsl = String::new();
    naga::back::hlsl::Writer::new(&mut hlsl, &options, &Default::default()).write(&module, &info, None).unwrap();
    assert!(hlsl.contains("scene_fragment") && hlsl.contains("scene_srgb"));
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
