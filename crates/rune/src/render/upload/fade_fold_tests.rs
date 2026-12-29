use super::*;

#[test]
fn disjoint_fade_fold_matches_isolated_layer_render_parity() {
    let _image_lock = crate::render::image_upload_offthread_tests::lock_gpu_image_test_shared();
    let Some(gpu) = Gpu::test_headless() else {
        return;
    };
    let (device, queue) = (&gpu.device, &gpu.queue);
    let size = (160u32, 64u32);
    let scope_clip = [8.0, 8.0, 152.0, 56.0];
    let mut scope = Instance::begin_layer(
        [0.0, 0.0, 160.0, 64.0],
        scope_clip,
        LayerSpec::default(),
    );
    scope.fade = pack_fade([20.0, 0.0, 20.0, 0.0], scope_clip, scope_clip);

    let bg = Instance {
        rect: [0.0, 0.0, 160.0, 64.0],
        fill: [0.08, 0.10, 0.14, 1.0],
        params: [0.0, KIND_RECT, 0.0, 1.0],
        clip: NO_CLIP,
        ..bytemuck::Zeroable::zeroed()
    };
    let children = [
        Instance {
            rect: [14.0, 16.0, 24.0, 32.0],
            radii: [6.0; 4],
            fill: [0.90, 0.25, 0.20, 1.0],
            params: [0.0, KIND_RECT, 0.0, 1.0],
            clip: NO_CLIP,
            ..bytemuck::Zeroable::zeroed()
        },
        Instance {
            rect: [52.0, 18.0, 36.0, 28.0],
            fill: [0.20, 0.78, 0.45, 0.85],
            border: [0.85, 0.92, 0.98, 0.85],
            params: [2.0, KIND_RECT, 0.0, 1.0],
            clip: NO_CLIP,
            ..bytemuck::Zeroable::zeroed()
        },
        Instance {
            rect: [108.0, 16.0, 34.0, 32.0],
            radii: [16.0; 4],
            fill: [0.22, 0.46, 0.94, 1.0],
            params: [0.0, KIND_RECT, 0.0, 1.0],
            clip: NO_CLIP,
            ..bytemuck::Zeroable::zeroed()
        },
    ];

    // Folded stream through `end_layer`.
    let mut folded = vec![bg, scope];
    folded.extend_from_slice(&children);
    let mut marks = Vec::new();
    end_layer(&mut folded, &mut [], &mut marks, 1, 0);
    assert_eq!(folded.len(), 1 + children.len(), "disjoint faded row must fold inline");
    assert!(folded.iter().all(|i| i.kind() != Some(crate::render::Kind::Layer)));

    // Explicit isolated reference stream (exact same scope + children + LayerEnd).
    let mut isolated = vec![bg, scope];
    isolated.extend_from_slice(&children);
    isolated.push(Instance::end_layer());

    let mut atlas = Atlas::new();
    let mut render_stream = |stream: &[Instance], clear| -> Vec<u8> {
        let mut renderer = Renderer::new(device, OFFSCREEN_FORMAT);
        renderer.attach_gpu(&gpu);
        let target = Offscreen::new(device, size.0, size.1);
        renderer.prepare(device, queue, &mut atlas, stream, size);
        let mut enc = device.create_command_encoder(&Default::default());
        renderer.draw(&mut enc, &target.view, clear);
        target.copy(&mut enc);
        renderer.submit(queue, enc);
        target.read(device)
    };

    let px_folded = render_stream(&folded, [0.0, 0.0, 0.0, 1.0]);
    let px_isolated = render_stream(&isolated, [0.0, 0.0, 0.0, 1.0]);
    let src_folded = render_stream(&folded[1..], [0.0; 4]);
    let src_isolated = render_stream(&isolated[1..], [0.0; 4]);
    let background = &px_isolated[..4];
    assert_eq!(background, &px_folded[..4]);
    let rrect_sdf = |px: f32, py: f32, rect: [f32; 4], r: f32| -> f32 {
        let (cx, cy) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        let (qx, qy) = ((px - cx).abs() - (rect[2] * 0.5 - r), (py - cy).abs() - (rect[3] * 0.5 - r));
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };
    let mut interior_max_lsb = 0u8;
    let mut opaque_interior_max_lsb = 0u8;
    let mut opaque_interior_pixels = 0usize;
    for y in 0..size.1 as usize {
        for x in 0..size.0 as usize {
            let base = (y * size.0 as usize + x) * 4;
            let px_max = (0..4).fold(0u8, |m, c| m.max(px_folded[base + c].abs_diff(px_isolated[base + c])));
            let src = &src_folded[base..base + 4];
            let layer = &src_isolated[base..base + 4];
            assert!(src.iter().zip(layer).all(|(a, b)| a.abs_diff(*b) <= 1),
                "fade source at ({x}, {y}) must match within 1 LSB: {src:?} vs {layer:?}");

            // UNORM blending can round both a source channel and inverse alpha up by one.
            // Allow the accumulated bit only if both composites match integer source-over exactly.
            if px_max > 1 {
                assert!(px_max == 2 && ((8..28).contains(&x) || (132..152).contains(&x)),
                    "unexpected difference at ({x}, {y}): {px_max}");
                for (source, pixels) in [(src, &px_folded), (layer, &px_isolated)] {
                    let inverse = 255 - u32::from(source[3]);
                    for c in 0..4 {
                        let under = (u32::from(background[c]) * inverse + 127) / 255;
                        let expected = (u32::from(source[c]) + under).min(255);
                        assert_eq!(u32::from(pixels[base + c]), expected, "({x}, {y}) channel {c}");
                    }
                }
            }
            // Strictly inside the non-fade interior ([8 + 20 .. 152 - 20]), clip_alpha == 1.0.
            if (29..131).contains(&x) && (9..55).contains(&y) {
                interior_max_lsb = interior_max_lsb.max(px_max);
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let in_translucent = (51..89).contains(&x) && (17..47).contains(&y);
                let on_aa_edge = rrect_sdf(px, py, children[0].rect, 6.0).abs() < 0.5
                    || rrect_sdf(px, py, children[2].rect, 16.0).abs() < 0.5;
                if !in_translucent && !on_aa_edge {
                    opaque_interior_max_lsb = opaque_interior_max_lsb.max(px_max);
                    opaque_interior_pixels += 1;
                }
            }
        }
    }
    assert!(opaque_interior_pixels > 0);
    assert_eq!(
        opaque_interior_max_lsb, 0,
        "all opaque non-fade interior pixels (children[0], children[2], bg) must match at exact 0 LSB",
    );
    assert!(
        interior_max_lsb <= 1,
        "translucent child and 1 px AA edges must stay within <= 1 LSB on Rgba8Unorm, got {interior_max_lsb}",
    );
    // On unquantized Rgba16Float targets, verify algebraic parity across the entire fade ramp.
    let render_f16 = |stream: &[Instance]| -> Vec<u8> {
        let mut r = Renderer::new(device, rune_gpu::TextureFormat::Rgba16Float);
        r.attach_gpu(&gpu);
        let target = Offscreen::with_format(device, size.0, size.1, rune_gpu::TextureFormat::Rgba16Float);
        let mut local_atlas = Atlas::new();
        r.prepare(device, queue, &mut local_atlas, stream, size);
        let mut enc = device.create_command_encoder(&Default::default());
        r.draw(&mut enc, &target.view, [0.0, 0.0, 0.0, 1.0]);
        target.copy(&mut enc);
        r.submit(queue, enc);
        target.read(device)
    };
    let f16_folded = render_f16(&folded);
    let f16_isolated = render_f16(&isolated);
    let max_f16_diff = f16_folded
        .chunks_exact(2)
        .zip(f16_isolated.chunks_exact(2))
        .map(|(a, b)| {
            let fa = f16_bits_to_f32(u16::from_le_bytes([a[0], a[1]]));
            let fb = f16_bits_to_f32(u16::from_le_bytes([b[0], b[1]]));
            (fa - fb).abs()
        })
        .fold(0.0f32, f32::max);
    assert!(
        max_f16_diff <= 1e-3,
        "Rgba16Float folded scroll-fade row must match isolated layer algebraically, got max diff {max_f16_diff}",
    );
}
