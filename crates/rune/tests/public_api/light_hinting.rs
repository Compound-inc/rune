use rune::{Color, Cx, El, Env, Family, FontSmoothing, Runtime, TextStyle, col, text};

fn view(enabled: &bool, _: &mut Cx<bool>) -> El {
    let label = |key: &str, fit: bool| {
        let label = text("Haven 089")
            .key(key)
            .font(TextStyle::new(19., 400.).family(Family::Named("Geist Mono")))
            .color(Color::BLACK);
        let label = if fit { label.light_hinting() } else { label };
        label.size(180., 40.).fill(Color::WHITE)
    };
    col()
        .child(label("first", *enabled))
        .child(label("next", false))
}

#[test]
fn light_hinting_keeps_layout_and_surrounding_labels_stable() {
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        let mut rt = Runtime::new(false, view, (180., 80.), Env::new(true, scale));
        rt.set_font_smoothing(FontSmoothing::WindfoilChromium);
        rt.set_paint_keep_strict(true);
        rt.frame(0.);
        let first = rt.presented("first").unwrap().0;
        let next = rt.presented("next").unwrap().0;
        for enabled in [true, false, true, false] {
            rt.update(move |state, _| *state = enabled);
            rt.frame(0.);
            assert_eq!(rt.presented("first").unwrap().0, first);
            assert_eq!(rt.presented("next").unwrap().0, next);
            assert_eq!(rt.font_smoothing(), FontSmoothing::WindfoilChromium);
            assert_eq!(rt.paint_keep_mismatches(), 0);
        }
    }
}

#[cfg(all(
    feature = "cpu-boot",
    feature = "embedded-fonts",
    not(target_arch = "wasm32")
))]
#[test]
fn opt_in_repaints_only_that_label_and_honors_explicit_smoothing() {
    fn pixels(rt: &mut Runtime<bool>, key: &str) -> Vec<u8> {
        rt.capture_subtree_pixels(key)
            .unwrap()
            .with_rgba(|_, _, rgba| rgba.to_vec())
            .unwrap()
    }
    for mode in [FontSmoothing::WindfoilChromium, FontSmoothing::Off] {
        let mut rt = Runtime::new(false, view, (180., 80.), Env::new(true, 1.25));
        let font = include_bytes!("../../../../www/public/fonts/geist-mono.ttf");
        rt.add_static_font(font);
        rt.set_font_smoothing(mode);
        rt.set_paint_keep_strict(true);
        rt.frame(0.);
        let initial = pixels(&mut rt, "first");
        let sibling = pixels(&mut rt, "next");
        for enabled in [true, false, true, false] {
            rt.update(move |state, _| *state = enabled);
            rt.frame(0.);
            let changed = pixels(&mut rt, "first") != initial;
            assert_eq!(
                changed,
                enabled && cfg!(feature = "autohint") && mode == FontSmoothing::WindfoilChromium
            );
            assert_eq!(pixels(&mut rt, "next"), sibling);
            assert_eq!(rt.font_smoothing(), mode);
            assert_eq!(rt.paint_keep_mismatches(), 0);
        }
    }
}
