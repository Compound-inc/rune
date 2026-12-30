#[cfg(any(feature = "autohint", feature = "light-hinting"))]
use super::super::{HintKind, Pen, hinted};
use super::{AutoHintMetrics, Grid, fit_overshoot};
#[cfg(any(feature = "autohint", feature = "light-hinting"))]
use rune_font::{FontRef, GlyphScratch};
use rune_svg::Command;

#[test]
fn missing_zones_and_unusable_sizes_leave_design_outlines_alone() {
    let fallback = AutoHintMetrics::from_units_per_em(2048, 16.);
    assert!(Grid::new(&fallback).is_none());
    assert_eq!(fit_overshoot(0.25), 0.);
    assert_eq!(fit_overshoot(0.5), 0.5);
    assert_eq!(fit_overshoot(0.75), 0.5);
    assert_eq!(fit_overshoot(1.), 1.);
}

#[cfg(any(feature = "autohint", feature = "light-hinting"))]
#[test]
fn fitted_outlines_preserve_x_and_reach_integer_cap_heights() {
    let font = FontRef::from_data(include_bytes!(
        "../../../rune-text-fonts/assets/web/Inter-Regular.ttf"
    ))
    .unwrap();
    let gid = font.cmap().unwrap().map('H').unwrap();
    for ppem in [11.5, 14., 16.25, 19.5, 24.5, 35., 45.] {
        let metrics = AutoHintMetrics::from_font(&font, ppem, &[]);
        let grid = Grid::new(&metrics).unwrap();
        let mut design = Vec::new();
        font.outline_glyph_scaled(
            gid,
            &[],
            metrics.scale(),
            &mut GlyphScratch::new(),
            &mut Pen(&mut design),
        )
        .unwrap();
        let fitted = hinted(&font, 0x2050, 0, &[], gid.to_u16(), ppem, HintKind::Light).unwrap();
        assert_eq!(design.len(), fitted.len());
        let mut top = 0f32;
        for (plain, fitted) in design.iter().zip(&fitted) {
            match (plain, fitted) {
                (Command::MoveTo(a), Command::MoveTo(b))
                | (Command::LineTo(a), Command::LineTo(b)) => {
                    assert_eq!(a.x, b.x);
                    top = top.max(b.y);
                }
                (Command::Close, Command::Close) => {}
                pair => panic!("unexpected capital outline {pair:?}"),
            }
        }
        assert_eq!(top, grid.fitted[3]);
        assert_eq!(top, top.round());
        assert_eq!(
            fitted,
            hinted(&font, 0x2050, 0, &[], gid.to_u16(), ppem, HintKind::Light).unwrap()
        );
    }
}

#[cfg(any(feature = "autohint", feature = "light-hinting"))]
#[test]
fn light_grids_are_shared_across_glyphs_and_released_on_rest() {
    use super::super::{HINTERS_KEPT, HINTERS_MADE, hinters_len_for_test, trim_thread_scratch};

    let font = FontRef::from_data(include_bytes!(
        "../../../rune-text-fonts/assets/web/Inter-Regular.ttf"
    ))
    .unwrap();
    let glyph = |ch, size, coords: &[i16]| {
        let gid = font.cmap().unwrap().map(ch).unwrap();
        hinted(&font, 0x2051, 0, coords, gid.to_u16(), size, HintKind::Light).unwrap();
    };
    trim_thread_scratch(true);
    let start = HINTERS_MADE.get();
    glyph('A', 16., &[]);
    glyph('H', 16., &[]);
    assert_eq!(HINTERS_MADE.get() - start, 1);
    glyph('A', 16., &[8192]);
    glyph('A', 16.5, &[]);
    trim_thread_scratch(false);
    glyph('H', 16., &[]);
    assert_eq!(HINTERS_MADE.get() - start, 3);
    for n in 0..HINTERS_KEPT {
        glyph('H', 24. + n as f32, &[]);
    }
    assert_eq!(hinters_len_for_test(), HINTERS_KEPT);
    glyph('A', 16., &[]);
    assert_eq!(HINTERS_MADE.get() - start, HINTERS_KEPT + 4);
    trim_thread_scratch(true);
    assert_eq!(hinters_len_for_test(), 0);
}

#[test]
fn compressed_stem_gaps_never_invert_contours() {
    let grid = Grid {
        ppem: 16.,
        stretch: 1.07,
        reference: [-3., 0., 8.5, 10.5],
        fitted: [-3., 0., 9., 11.],
        overshoot: [0.15, 0.13],
    };
    for anchors in [
        [(1., 1.), (2., 1.01)],
        [(0., 0.), (8.5, 9.)],
        [(-3., -3.), (0., 0.)],
    ] {
        let mut previous = f32::NEG_INFINITY;
        for i in -1024..3072 {
            let y = grid.map(i as f32 / 256., &anchors);
            assert!(y.is_finite() && y >= previous);
            previous = y;
        }
    }
}

#[test]
fn paths_outside_all_zones_stay_unchanged() {
    let grid = Grid {
        ppem: 16.,
        stretch: 1.07,
        reference: [-3., 0., 8.5, 10.5],
        fitted: [-3., 0., 9., 11.],
        overshoot: [0.15, 0.13],
    };
    let original = [
        Command::MoveTo([0., 4.].into()),
        Command::QuadTo([0., 5.].into(), [1., 6.].into()),
        Command::CurveTo([2., 5.].into(), [3., 4.].into(), [0., 4.].into()),
        Command::Close,
    ];
    let mut fitted = original;
    grid.fit(&mut fitted);
    assert_eq!(original, fitted);
}
