use crate::{SvgOptions, render_svg_rgba};

fn image(filter: &str, side: u32) -> Vec<u8> {
    let svg = format!(
        r#"<svg viewBox="0 0 64 64" width="64" height="64">
            <g style="filter:{filter}"><rect x="24" y="24" width="16" height="16" fill="red"/></g>
        </svg>"#
    );
    let mut options = SvgOptions::default();
    options.budget.max_side = side;
    let (w, h, _, pixels) = render_svg_rgba(svg.as_bytes(), side, &options).unwrap();
    assert_eq!((w, h), (side, side));
    pixels
}

fn alpha(pixels: &[u8], side: u32, x: u32, y: u32) -> u8 {
    pixels[((y * side + x) * 4 + 3) as usize]
}

#[test]
fn css_shadow_follows_the_offset_at_each_scale() {
    for side in [64, 96, 128, 168, 192] {
        let pixels = image("drop-shadow(-10px 10px 2px black)", side);
        let at = |x, y| alpha(&pixels, side, x * side / 64, y * side / 64);
        assert_eq!(at(32, 32), 255);
        assert!(at(17, 47) > 190, "missing shadow at {side}px");
        assert_eq!(at(50, 14), 0);
    }
}

#[test]
fn css_blur_and_chained_shadows_extend_past_the_source_layer() {
    let blurred = image("blur(6px)", 192);
    assert!(alpha(&blurred, 192, 96, 139) > 16);
    assert!(alpha(&blurred, 192, 52, 96) > 16);
    let chain = image("drop-shadow(5px 0 0 black) drop-shadow(5px 0 0 black)", 192);
    assert_eq!(alpha(&chain, 192, 149, 96), 255);
    assert_eq!(alpha(&chain, 192, 150, 96), 0);
}

#[test]
fn offscreen_shadow_does_not_enlarge_the_surface_or_lose_the_source() {
    let pixels = image("drop-shadow(1000000px -1000000px 0 black)", 128);
    assert_eq!(alpha(&pixels, 128, 64, 64), 255);
    assert_eq!(pixels.chunks_exact(4).filter(|px| px[3] > 0).count(), 32 * 32);
}

#[test]
fn fractional_source_keeps_the_last_antialiased_pixel_of_a_shifted_shadow() {
    let svg = br#"<svg viewBox="0 0 64 64" width="64" height="64">
        <g style="filter:drop-shadow(20px 20px 0 black)">
            <rect x="24.75" y="24.75" width="16" height="16" fill="red"/>
        </g>
    </svg>"#;
    let (_, _, _, pixels) = render_svg_rgba(svg, 64, &SvgOptions::default()).unwrap();
    let edge = alpha(&pixels, 64, 40, 40);
    assert!((1..255).contains(&edge));
    assert_eq!(alpha(&pixels, 64, 60, 60), edge);
}
