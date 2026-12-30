use super::*;
use crate::el::ScrollSpec;

const PROSE: &str = "Amber lantern orchard quiet harbor, copper meadow signal drift. Pebble willow \
    ember tide under a juniper kestrel; nimbus opal prism and a quiet harbor beneath the lantern. ";

fn prose(_: &(), _: &mut Cx<()>) -> El {
    col().key("scroll").size(320.0, 240.0).scroll(ScrollSpec { stick_bottom: false }).children((0..40).map(|i| {
        crate::text(format!("{i}. {}", PROSE.repeat(1 + i % 3))).key(format!("p{i}"))
            .font(crate::TextStyle::new(13.0, 400.0)).color(crate::Color::WHITE).w_full()
    }))
}

fn instance_bytes(rt: &Runtime<()>) -> Vec<u8> {
    bytemuck::cast_slice(&rt.instances).to_vec()
}

/// Replaying cached glyph quads must match a fresh scroll to the same offset.
#[test]
fn scrolling_replays_glyphs_it_has_drawn() {
    let mut rt = Runtime::new((), prose, (320.0, 240.0), Env::new(true, 2.0));
    rt.frame(0.0);
    for _ in 0..12 {
        rt.wheel(160.0, 120.0, -7.0);
        rt.frame(1.0 / 120.0);
    }
    for _ in 0..12 {
        rt.wheel(160.0, 120.0, 7.0);
        rt.frame(1.0 / 120.0);
    }
    for _ in 0..12 {
        rt.wheel(160.0, 120.0, -7.0);
        rt.frame(1.0 / 120.0);
    }
    for _ in 0..30 { rt.frame(1.0 / 120.0); }

    let mut fresh = Runtime::new((), prose, (320.0, 240.0), Env::new(true, 2.0));
    fresh.frame(0.0);
    fresh.wheel(160.0, 120.0, -84.0);
    for _ in 0..30 { fresh.frame(1.0 / 120.0); }
    assert_eq!(fresh.scroll.scrolls.values().next().map(|s| s.offset), rt.scroll.scrolls.values().next().map(|s| s.offset));
    assert!(rt.instances.len() > 200);
    assert!(instance_bytes(&rt) == instance_bytes(&fresh), "replayed glyphs draw as freshly walked ones");
}

#[test]
fn integral_scroll_returns_text_to_the_atlas_before_idle() {
    use crate::motion_gate::{self, Recording, Run};
    use rune_runtime_paint::runtime::paint::build::scroll_pose::rigid::should_snap_scroll_to_pixels;

    let mut cells: Vec<(String, motion_gate::Job)> = Vec::new();
    for (scale, outlines) in [(1.0, true), (1.25, true), (2.0, true), (2.0, false)] {
        cells.push((format!("scroll-text-landing/{scale}/{outlines}"), Box::new(move || {
            let size = (320.0, 240.0);
            let mut rt = Runtime::new((), prose, size, Env::new(true, scale));
            rt.set_paint_keep_strict(true);
            rt.set_system_reduced_motion(false);
            rt.set_font_smoothing(crate::FontSmoothing::WindfoilChromium);
            rt.text.atlas.outlines.set_support(crate::text::outline::Support::Drawn);
            rt.set_outline_gliding(outlines);
            rt.frame(0.0);
            // Run::new enables paint ranks, which flatten the spatial scroll under test.
            let mut run = Run {
                rt, rec: Recording::new(size, 120.0), dt: 1.0 / 120.0, draw: None, raster: Default::default(),
            };
            run.step();
            run.act("wheel", |rt| { rt.wheel(160.0, 120.0, -84.0); });
            assert!(run.rt.paint.spatial.has_scroll_entry());
            let gliding = outlines && !should_snap_scroll_to_pixels(scale, outlines);
            let check = |rt: &Runtime<()>, outline| {
                let mut glyphs = rt.instances.iter().filter(|q| q.kind() == Some(crate::render::Kind::Glyph));
                assert!(glyphs.clone().count() > 200);
                assert!(glyphs.all(|q| (q.radii[3] > 0.0) == outline));
                assert_eq!(rt.scroll_offset_f64("scroll"), Some((0.0, 84.0)));
                assert_eq!(rt.paint_keep_mismatches(), 0);
            };
            check(&run.rt, gliding);
            if gliding {
                assert!(run.rt.animating, "the last direct delta must wake the landing frame");
                run.step();
                check(&run.rt, true);
                assert!(run.rt.animating, "placing masks must wake the atlas frame");
                run.step();
                check(&run.rt, false);
            }
            assert!(!run.rt.animating, "resting atlas text should idle");
            run.quiet();
            for _ in 0..10 {
                run.step();
                assert_eq!(run.rec.awake.last(), Some(&false));
                check(&run.rt, false);
            }
            run.rec
        })));
    }
    motion_gate::gate_rows(cells, &[]);
}

/// A secret's glyphs never stay in the replay cache.
#[test]
fn secure_fields_keep_no_glyphs() {
    fn view(s: &crate::TextEdit, _: &mut Cx<crate::TextEdit>) -> El {
        crate::text_input(s, crate::TextStyle::new(16.0, 400.0)).single_line().secure()
            .key("secret").size(200.0, 40.0).on_edit(|s: &mut crate::TextEdit| s)
    }
    let mut rt = Runtime::new(crate::TextEdit::new("hunter2"), view, (200.0, 40.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.instances.iter().any(|q| q.kind() == Some(crate::render::Kind::Glyph)));
    assert_eq!(rt.text.cached_layout_count(), 0, "secure fields must not cache shaped layouts");
}
