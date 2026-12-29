use super::{Bucket, ShaderSpec, compile_shader_spec, inventory::DxbcLayoutKind, spv_options};

#[test]
fn flat_vertex_field_reuse_matches_explicit_branch_local_bindings() {
    let mut spec = ShaderSpec {
        bucket: Bucket::Flat,
        label: "flat clip",
        wgsl: r#"
struct In { @location(0) clip: vec4<f32>, @location(1) rect: vec4<f32> }
@vertex fn vs(i: In) -> @builtin(position) vec4<f32> {
    if i.rect.x > 0.0 {
        return vec4<f32>(i.clip.x, i.clip.y, i.rect.zw);
    } else {
        return vec4<f32>(i.clip.z, i.clip.w, i.rect.xy);
    }
}
"#
        .to_owned(),
        dxbc_layout: DxbcLayoutKind::ShaderDeclared,
        override_variants: vec![],
        dxbc_only: false,
    };
    let compile = |s: &ShaderSpec| {
        compile_shader_spec(s, &spv_options(), None)
            .unwrap()
            .pop()
            .unwrap()
    };
    let flat = compile(&spec);
    spec.bucket = Bucket::Uber;
    let original = compile(&spec);
    assert_eq!(flat.key, original.key);
    assert!(flat.words.len() < original.words.len());

    spec.wgsl = spec
        .wgsl
        .replace("i.clip.", "clip.")
        .replace("return vec4", "let clip = i.clip; return vec4");
    assert_eq!(flat.words, compile(&spec).words);
}
