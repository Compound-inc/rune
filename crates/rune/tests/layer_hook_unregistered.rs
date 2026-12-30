//! Isolated subprocess integration test for lazy `LAYER_EFFECTS_HOOK` registration.
//!
//! Because `LAYER_EFFECTS_HOOK` is a process-wide `OnceLock`, each scenario executes in its own
//! fresh child process of this test binary starting from `layer_effects_registered() == false`:
//! 1. Flat, non-interactive `App` keeps `layer_effects_registered() == false` so Thin LTO can
//!    dead-strip the offscreen layer pipeline from static apps.
//! 2. Each of the 9 `El::effect_*` sibling setters (without `El::effect`) independently flips
//!    `layer_effects_registered()` from `false` to `true` and emits balanced
//!    `Kind::Layer` / `Kind::LayerEnd` pairs under `.dim(0.5)`.
//! 3. A press-toggled container mount and unmount (using only default `Commit::Animate` and
//!    `Transition::opacity()`, with no explicit opacity/blur/effect modifiers) independently
//!    registers `LAYER_EFFECTS_HOOK` and emits balanced `Kind::Layer` / `Kind::LayerEnd` pairs
//!    mid-fade on both enter and exit.
//! 4. Focusing a `text_input` inside a plain `scroll` viewport (with zero `effect*` or
//!    `on_press` modifiers) registers `LAYER_EFFECTS_HOOK` on pointer click (`Commit::Instant`)
//!    and emits balanced mid-fade `Kind::Layer` / `Kind::LayerEnd` records on animated focus
//!    (`Key::Tab` and `Tx::focus` + `Tx::animated`), running `Renderer::prepare_ui` without
//!    panicking.
//! 5. Every interactive `El`, `Tx`, handler, selection, virtual-list, and popup-menu entry point
//!    independently registers `LAYER_EFFECTS_HOOK` from an unregistered process.

#![cfg(not(target_arch = "wasm32"))]

use std::process::Command;

use rune::render::{Gpu, OFFSCREEN_FORMAT};
use rune::{
    App, AppSpec, BackGestureHandler, Color, Cx, DragItem, El, Env, ErasedMenuItem, Key, KeyEvent,
    MenuActionHandler, MenuItem, Mods, PasteContentHandler, PasteHandler, PointerLockHandler,
    PopupMenu, Runtime, ScrollSpec, SecretEditLens, SecretInput, TextEdit, TextStyle, Tx, a11y,
    col, el, row, text, text_input,
};
use rune_render_fx::layers::layer_effects_registered;
use rune_render_core::{Kind, Renderer};

const CHILD_ENV: &str = "RUNE_LAYER_HOOK_CASE";

fn layer_counts(instances: &[rune_render_core::Instance]) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut depth = 0isize;
    for inst in instances {
        match inst.kind() {
            Some(Kind::Layer) => {
                opens += 1;
                depth += 1;
            }
            Some(Kind::LayerEnd) => {
                closes += 1;
                depth -= 1;
                assert!(depth >= 0, "Kind::LayerEnd without matching Kind::Layer");
            }
            _ => {}
        }
    }
    assert_eq!(depth, 0, "unbalanced Kind::Layer ({opens}) / Kind::LayerEnd ({closes})");
    (opens, closes)
}

fn flat_view(_: &(), _: &mut Cx<()>) -> El {
    col()
        .size(240.0, 120.0)
        .child(el().key("swatch").size(80.0, 24.0).fill(Color::WHITE))
        .child(text("flat"))
}

struct EffectCase {
    build: fn(El) -> El,
}

fn effect_case_view(state: &EffectCase, _: &mut Cx<EffectCase>) -> El {
    col()
        .size(240.0, 120.0)
        .child((state.build)(el().key("slot").size(120.0, 60.0)).dim(0.5))
}

struct ToggleApp {
    show: bool,
}

fn toggle_view(state: &ToggleApp, _: &mut Cx<ToggleApp>) -> El {
    let mut root = col().size(240.0, 160.0).child(
        el().key("toggle")
            .size(80.0, 32.0)
            .fill(Color::WHITE)
            .on_press(|s: &mut ToggleApp| s.show = !s.show),
    );
    if state.show {
        root = root.child(
            col()
                .key("panel")
                .size(160.0, 60.0)
                .child(el().key("child-a").size(60.0, 24.0).fill(Color::WHITE))
                .child(el().key("child-b").size(60.0, 24.0).fill(Color::BLACK)),
        );
    }
    root
}

#[derive(Default)]
struct FieldScrollApp {
    edit: TextEdit,
}

fn field_scroll_view(state: &FieldScrollApp, _: &mut Cx<FieldScrollApp>) -> El {
    let mut list = col()
        .size(240.0, 160.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(
            text_input(&state.edit, TextStyle::new(14.0, 400.0))
                .key("field")
                .size(200.0, 32.0)
                .on_edit(|s: &mut FieldScrollApp| &mut s.edit),
        );
    if state.edit.focused {
        list = list.child(
            row()
                .key("focus-actions")
                .size(200.0, 32.0)
                .child(el().key("badge-a").size(60.0, 24.0).fill(Color::WHITE))
                .child(el().key("badge-b").size(60.0, 24.0).fill(Color::BLACK)),
        );
    }
    list
}

fn prepare_ui_if_gpu<S: 'static>(
    gpu: Option<&Gpu>,
    renderer: Option<&mut Renderer>,
    rt: &mut Runtime<S>,
    size: (u32, u32),
) {
    if let (Some(gpu), Some(renderer)) = (gpu, renderer) {
        let paint = rt.paint_buffers_mut();
        renderer.prepare_ui(&gpu.device, &gpu.queue, paint.atlas, paint.instances, size);
    }
}

fn run_flat_case() {
    let mut flat_rt = App::new(AppSpec::new("Flat", (240.0, 120.0), || (), flat_view))
        .headless_runtime((240.0, 120.0), Env::new(true, 1.0));
    flat_rt.frame(0.0);
    flat_rt.frame(1.0 / 60.0);
    assert!(
        !layer_effects_registered(),
        "flat non-interactive col must leave LAYER_EFFECTS_HOOK unregistered"
    );
    assert_eq!(
        layer_counts(flat_rt.instances()),
        (0, 0),
        "flat col must emit no Kind::Layer records"
    );
}

fn run_effect_case(name: &str, build: fn(El) -> El) {
    let mut rt = App::new(AppSpec::new(
        "EffectCase",
        (240.0, 120.0),
        || EffectCase { build: |e| e },
        effect_case_view,
    ))
    .init(move || EffectCase { build })
    .headless_runtime((240.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(
        layer_effects_registered(),
        "El::{name} without El::effect must register LAYER_EFFECTS_HOOK"
    );
    let (opens, closes) = layer_counts(rt.instances());
    assert!(
        opens >= 1 && opens == closes,
        "El::{name}.dim(0.5) must emit balanced Kind::Layer / Kind::LayerEnd (got {opens}/{closes})"
    );
}

fn run_press_toggle_fade_case() {
    let mut toggle_rt = App::new(AppSpec::new(
        "Toggle",
        (240.0, 160.0),
        || ToggleApp { show: false },
        toggle_view,
    ))
    .headless_runtime((240.0, 160.0), Env::new(true, 1.0));
    toggle_rt.frame(0.0);
    assert!(
        layer_effects_registered(),
        "El::on_press in toggle_view must register LAYER_EFFECTS_HOOK"
    );

    toggle_rt.pointer_down(20.0, 16.0);
    toggle_rt.pointer_up(20.0, 16.0);
    let mut saw_enter_layer = false;
    for _ in 0..10 {
        toggle_rt.frame(1.0 / 60.0);
        let (opens, closes) = layer_counts(toggle_rt.instances());
        if opens > 0 && opens == closes {
            saw_enter_layer = true;
            break;
        }
    }
    assert!(toggle_rt.state.show, "press must mount panel");
    assert!(layer_effects_registered());
    assert!(
        saw_enter_layer,
        "press-toggled container mount mid-fade must emit balanced Kind::Layer"
    );

    for _ in 0..120 {
        if !toggle_rt.frame(1.0 / 60.0) {
            break;
        }
    }

    toggle_rt.pointer_down(20.0, 16.0);
    toggle_rt.pointer_up(20.0, 16.0);
    let mut saw_exit_layer = false;
    for _ in 0..10 {
        toggle_rt.frame(1.0 / 60.0);
        let (opens, closes) = layer_counts(toggle_rt.instances());
        if opens > 0 && opens == closes {
            saw_exit_layer = true;
            break;
        }
    }
    assert!(!toggle_rt.state.show, "second press must unmount panel");
    assert!(layer_effects_registered());
    assert!(
        saw_exit_layer,
        "press-toggled container unmount mid-fade must emit balanced Kind::Layer"
    );
}

fn run_focus_text_input_in_scroll_click_case() {
    let mut rt = App::new(AppSpec::new(
        "FieldScrollClick",
        (240.0, 160.0),
        FieldScrollApp::default,
        field_scroll_view,
    ))
    .headless_runtime((240.0, 160.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(
        layer_effects_registered(),
        "text_input inside plain scroll must register LAYER_EFFECTS_HOOK"
    );
    assert!(!rt.state.edit.focused);

    let gpu = Gpu::test_headless();
    let mut renderer = gpu.as_ref().map(|g| Renderer::new(&g.device, OFFSCREEN_FORMAT));
    prepare_ui_if_gpu(gpu.as_ref(), renderer.as_mut(), &mut rt, (240, 160));

    // Pointer click on text_input forces Commit::Instant (click.rs), so verify hook registration,
    // focus transfer, balanced layer records, and GPU prepare_ui with zero panic.
    rt.pointer_down(20.0, 16.0);
    rt.pointer_up(20.0, 16.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.edit.focused, "clicking text_input must focus field");
    assert!(layer_effects_registered());
    let _ = layer_counts(rt.instances());
    prepare_ui_if_gpu(gpu.as_ref(), renderer.as_mut(), &mut rt, (240, 160));
}

fn run_focus_text_input_in_scroll_animated_case() {
    let mut rt = App::new(AppSpec::new(
        "FieldScrollAnimated",
        (240.0, 160.0),
        FieldScrollApp::default,
        field_scroll_view,
    ))
    .headless_runtime((240.0, 160.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(
        layer_effects_registered(),
        "text_input inside plain scroll must register LAYER_EFFECTS_HOOK"
    );
    assert!(!rt.state.edit.focused);

    let gpu = Gpu::test_headless();
    let mut renderer = gpu.as_ref().map(|g| Renderer::new(&g.device, OFFSCREEN_FORMAT));
    prepare_ui_if_gpu(gpu.as_ref(), renderer.as_mut(), &mut rt, (240, 160));

    // Focus via Tab (natural Commit::Animate) and step mid-fade while preparing UI on GPU.
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    let mut saw_tab_layer = false;
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
        let (opens, closes) = layer_counts(rt.instances());
        if opens > 0 && opens == closes {
            prepare_ui_if_gpu(gpu.as_ref(), renderer.as_mut(), &mut rt, (240, 160));
            saw_tab_layer = true;
            break;
        }
    }
    assert!(rt.state.edit.focused, "Tab must focus text_input");
    assert!(
        saw_tab_layer,
        "Tab-focused text_input mounting two-child row mid-fade must emit balanced Kind::Layer"
    );

    for _ in 0..120 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }

    // Blur and settle, then refocus via Tx::focus + animated commit and prepare mid-fade.
    rt.update(|_, tx| tx.blur());
    for _ in 0..120 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
    assert!(!rt.state.edit.focused, "tx.blur must unfocus field");

    rt.update(|_, tx| {
        tx.focus("field", true);
        tx.animated();
    });
    let mut saw_tx_focus_layer = false;
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
        let (opens, closes) = layer_counts(rt.instances());
        if opens > 0 && opens == closes {
            prepare_ui_if_gpu(gpu.as_ref(), renderer.as_mut(), &mut rt, (240, 160));
            saw_tx_focus_layer = true;
            break;
        }
    }
    assert!(rt.state.edit.focused, "tx.focus must focus field");
    assert!(
        saw_tx_focus_layer,
        "tx.focus mounting two-child row mid-fade must emit balanced Kind::Layer"
    );
}

const REGISTER_CASES: &[(&str, fn())] = &[
    ("text_input", || {
        let edit = TextEdit::new("");
        let _ = text_input(&edit, TextStyle::new(14.0, 400.0));
    }),
    ("selectable", || {
        let _ = text("copyable").selectable(true);
    }),
    ("virtual_rows", || {
        let _ = col().virtual_rows(1, 24.0, |_: &(), _| "r0".into(), |_: &(), _| el());
    }),
    ("virtual_grid_and_columns", || {
        let _ = col().virtual_grid(1, (32.0, 24.0), |_: &(), _| "tile".into(), |_, _| el());
        let _ = row().virtual_cols(1, 32.0, |_: &(), _| "col".into(), |_, _| el());
        assert!(!rune_el::el::used::growth_used());
        assert!(!rune_el::el::used::memo_used());
    }),
    ("growth", || {
        assert!(!rune_el::el::used::growth_used());
        let _ = col().growth(rune::GrowthSpec::default());
        assert!(rune_el::el::used::growth_used());
    }),
    ("popup_menu", || {
        let mut tx = Tx::default();
        tx.popup_menu(PopupMenu::new(), "trigger", |_: &mut (), _, _| {});
    }),
    ("tx_focus", || {
        let mut tx = Tx::default();
        tx.focus("field", false);
    }),
    ("tx_focus_in", || {
        let mut tx = Tx::default();
        tx.focus_in("scope", "field", false);
    }),
    ("tx_focus_when_shown", || {
        let mut tx = Tx::default();
        tx.focus_when_shown("field", false);
    }),
    ("tx_focus_when_shown_in", || {
        let mut tx = Tx::default();
        tx.focus_when_shown_in("scope", "field", false);
    }),
    ("tx_focus_next_in", || {
        let mut tx = Tx::default();
        tx.focus_next_in("scope", true);
    }),
    ("tx_focus_previous_in", || {
        let mut tx = Tx::default();
        tx.focus_previous_in("scope", true);
    }),
    ("tx_return_focus", || {
        let mut tx = Tx::default();
        tx.return_focus("field", false);
    }),
    ("tx_blur", || {
        let mut tx = Tx::default();
        tx.blur();
    }),
    ("tx_restore_menu_return_focus", || {
        let mut tx = Tx::default();
        tx.restore_menu_return_focus();
    }),
    ("tx_handoff_drag_out", || {
        let mut tx = Tx::default();
        tx.handoff_drag_out(DragItem::new().text("drag"));
    }),
    ("on_submit", || {
        let _ = el().on_submit(|_: &mut (), _: &mut Tx| {});
    }),
    ("on_spellcheck", || {
        let _ = el().on_spellcheck(true, |_: &mut (), _, _: &mut Tx| {});
    }),
    ("chain_on_input_key", || {
        let _ = el().chain_on_input_key(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("chain_on_submit", || {
        let _ = el().chain_on_submit(|_: &mut (), _: &mut Tx| {});
    }),
    ("paste_handler", || {
        let _ = PasteHandler::new(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("paste_handler_any", || {
        let _ = PasteHandler::any(|_, _| {});
    }),
    ("paste_handler_from_erased", || {
        let _ = PasteHandler::from_erased(|_, _, _| {});
    }),
    ("paste_content_handler", || {
        let _ = PasteContentHandler::new(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("paste_content_handler_any", || {
        let _ = PasteContentHandler::any(|_, _| {});
    }),
    ("paste_content_handler_from_erased", || {
        let _ = PasteContentHandler::from_erased(|_, _, _| {});
    }),
    ("on_paste", || {
        let _ = el().on_paste(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("on_paste_content", || {
        let _ = el().on_paste_content(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("chain_on_key", || {
        let _ = el().chain_on_key(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("chain_on_key_preview", || {
        let _ = el().chain_on_key_preview(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("chain_on_key_up", || {
        let _ = el().chain_on_key_up(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("chain_on_focus_change", || {
        let _ = el().chain_on_focus_change(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("chain_on_focus_within_change", || {
        let _ = el().chain_on_focus_within_change(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("on_step", || {
        let _ = el().on_step(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("modal", || {
        let _ = el().modal(true, |_: &mut ()| {});
    }),
    ("on_escape", || {
        let _ = el().on_escape(|_: &mut (), _: &mut Tx| {});
    }),
    ("chain_on_escape", || {
        let _ = el().chain_on_escape(|_: &mut (), _: &mut Tx| {});
    }),
    ("key_layer", || {
        let _ = el().key_layer(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("key_layer_up", || {
        let _ = el().key_layer_up(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("on_focus_group_move", || {
        let _ = el().on_focus_group_move(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("on_focus_group_move_handler", || {
        let _ = el().on_focus_group_move_handler(|_, _, _| {});
    }),
    ("on_a11y_action", || {
        let _ = el().on_a11y_action(|_: &mut (), _, _: a11y::Action, _: &mut Tx| false);
    }),
    ("on_a11y_text_action", || {
        let _ = el().on_a11y_text_action(|_: &mut (), _: a11y::A11yTextAction, _: &mut Tx| false);
    }),
    ("on_magic_tap", || {
        let _ = el().on_magic_tap(|_: &mut (), _: &mut Tx| false);
    }),
    ("on_at_bottom", || {
        let _ = el().on_at_bottom(|_: &mut (), _| {});
    }),
    ("on_growth_settled", || {
        let _ = el().on_growth_settled(|_: &mut ()| {});
    }),
    ("on_far_from_bottom", || {
        let _ = el().on_far_from_bottom(40.0, |_: &mut (), _| {});
    }),
    ("on_scroll_tail_gap", || {
        let _ = el().on_scroll_tail_gap(40.0, |_: &mut (), _| {});
    }),
    ("on_near_top", || {
        let _ = el().on_near_top(40.0, |_: &mut (), _| {});
    }),
    ("on_scroll_snap", || {
        let _ = el().on_scroll_snap(|_: &mut (), _| {});
    }),
    ("on_hover", || {
        let _ = el().on_hover(|_: &mut ()| {});
    }),
    ("on_hover_change", || {
        let _ = el().on_hover_change(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("on_pointer_move", || {
        let _ = el().on_pointer_move(|_: &mut (), _| {});
    }),
    ("on_long_press", || {
        let _ = el().on_long_press(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("on_secondary_press", || {
        let _ = el().on_secondary_press(|_: &mut (), _, _: &mut Tx| {});
    }),
    ("on_key", || {
        let _ = el().on_key(|_: &mut (), _, _: &mut Tx| false);
    }),
    ("menu_item", || {
        let _ = MenuItem::new("Open", |_: &mut (), _: &mut Tx| {});
    }),
    ("secret_edit_lens", || {
        let _ = SecretEditLens::new(|s: &mut SecretInput| s);
    }),
    ("back_gesture_handler", || {
        let _ = BackGestureHandler::any(|_, _| false);
    }),
    ("pointer_lock_handler", || {
        let _ = PointerLockHandler::any(|_, _| {});
    }),
    ("menu_action_handler", || {
        let _ = MenuActionHandler::any(|_| {});
    }),
];

fn run_optional_builders_case() {
    use rune_el::el::used;

    struct State {
        active: bool,
        width: rune::Live<f32>,
        caption: rune::LiveText,
    }

    fn view(s: &State, _: &mut Cx<State>) -> El {
        let tile = el().key("tile").size(80.0, 24.0).fill(Color::WHITE);
        let root = col().size(240.0, 120.0);
        if !s.active {
            return root.child(tile);
        }
        root.child(tile.live_width(&s.width).matched("box"))
            .child(text("caption").key("caption").size(180.0, 24.0).live_text(&s.caption))
            .child(rune::memo("footer", 1, || text("footer").key("footer")))
    }

    let state = State { active: false, width: rune::Live::new(80.0), caption: rune::LiveText::new("one") };
    let mut rt = Runtime::new(state, view, (240.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(!used::deferred_read_used());
    assert!(!used::flight_used());
    assert!(!used::text_flight_used());
    assert!(!used::live_dimension_used());
    assert!(!used::live_text_used());
    assert!(!used::memo_used());

    rt.update(|_, tx| tx.read_layout("tile", |s: &mut State, rect, tx| {
        assert_eq!(rect.unwrap()[2], 80.0);
        s.active = true;
        tx.instant();
    }));
    rt.frame(0.0);
    assert!(rt.state.active);
    assert!(used::deferred_read_used());
    assert!(used::flight_used());
    assert!(used::live_dimension_used());
    assert!(used::live_text_used());
    assert!(used::memo_used());

    let commits = rt.stats.commits;
    rt.state.width.set(96.0);
    rt.state.caption.set("two");
    rt.frame(1.0 / 60.0);
    let elements = rt.elements();
    let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    assert_eq!(find("tile").rect[2], 96.0);
    assert_eq!(find("caption").text.as_deref(), Some("two"));
    assert_eq!(find("footer").text.as_deref(), Some("footer"));
    assert_eq!(rt.stats.commits, commits);

    assert!(!used::text_flight_used());
    rt.update(|_, tx| tx.fly_text("caption", "footer"));
    rt.frame(1.0 / 60.0);
    assert!(used::text_flight_used());
}

const TEXT_CASES: &[(&str, fn() -> El, fn() -> bool)] = {
    use rune::{InlineIcon, InlineImage, Pixels, TextHighlight, TextPath};
    use rune_el::el::used;
    fn field() -> El { text_input(&TextEdit::new("field"), TextStyle::new(14.0, 400.0)) }
    &[
        ("text_stroke", || text("a").text_stroke(1.0, Color::BLACK), used::glyph_effects_used),
        ("text_shadow", || text("a").text_shadow(1.0, 2.0, 0.0, Color::BLACK), used::glyph_effects_used),
        ("text_path", || text("a").text_path(TextPath::arc([60.0, 60.0], 40.0, -2.0, -1.0)), used::text_path_used),
        ("inline_icon", || text("a").inline_icon(0, InlineIcon::image(Pixels::new())), used::inline_media_used),
        ("inline_image", || text("a").inline_image(0..1, InlineImage::new(Pixels::new(), 14.0, 9.0, 0.5)), used::inline_media_used),
        ("pill_inline_image", || field().pill_inline_image(|_| None), used::inline_media_used),
        ("highlight", || text("a").text_highlight(TextHighlight::caret(0, Color::BLACK)), used::text_highlight_used),
        ("highlights", || text("a").text_highlights([TextHighlight::new(0..1, Color::BLACK)]), used::text_highlight_used),
        ("highlight_texts", || text("a").highlight_texts(|_| [TextHighlight::new(0..1, Color::BLACK)]), used::text_highlight_used),
        ("field_highlight", || field().text_highlight(TextHighlight::caret(0, Color::BLACK)), used::text_highlight_used),
        ("field_highlights", || field().text_highlights([TextHighlight::new(0..1, Color::BLACK)]), used::text_highlight_used),
    ]
};

fn run_optional_text_case(build: fn() -> El, used: fn() -> bool) {
    fn view(active: &Option<fn() -> El>, _: &mut Cx<Option<fn() -> El>>) -> El {
        active.map_or_else(|| text("plain"), |build| build())
    }

    let mut rt = Runtime::new(None, view, (180.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(TEXT_CASES.iter().all(|(_, _, flag)| !flag()));
    rt.update(|state, _| *state = Some(build));
    rt.frame(1.0 / 60.0);
    assert!(used());
}

fn run_late_keymap_case() {
    use rune_el::el::used;
    use std::cell::Cell;

    fn view(has_label: &Cell<bool>, cx: &mut Cx<Cell<bool>>) -> El {
        has_label.set(cx.shortcut_label("save").is_some());
        el().size(40.0, 40.0)
    }

    let mut rt = Runtime::new(Cell::new(false), view, (40.0, 40.0), Env::default());
    rt.frame(0.0);
    assert!(!used::keymap_used());
    assert!(!rt.state.get());

    rt.set_keymap(rune::Keymap::new().bind("ctrl+s", "save"));
    rt.frame(0.0);
    assert!(used::keymap_used());
    assert!(rt.state.get());
    rt.clear_keymap();
    rt.frame(0.0);
    assert!(!rt.state.get());
}

fn run_late_handlers_case() {
    use rune_el::el::used;
    use std::cell::Cell;
    use std::rc::Rc;

    struct Items(Cell<u64>);
    impl rune::VirtualItems for Items {
        fn version(&self) -> u64 { self.0.get() }
        fn keys(&self) -> Vec<String> { vec![format!("item-{}", self.version())] }
        fn build(&self, _: &str) -> El { el().absolute(0.0, 0.0).size(10.0, 10.0) }
    }

    #[derive(Default)]
    struct State {
        items: Option<Rc<Items>>,
        actions: u32,
        presented: u32,
        captured: u32,
    }

    fn view(s: &State, _: &mut Cx<State>) -> El {
        let root = col().size(240.0, 120.0);
        let Some(items) = &s.items else { return root; };
        root.child(
            el().key("trigger").size(40.0, 40.0).focusable(true)
                .on_action_id("save", |s: &mut State, _| { s.actions += 1; true })
                .portal("layer", el().key("flyout").size(10.0, 10.0)),
        )
        .child(el().key("nodes").size(100.0, 40.0).virtual_items(items.clone()))
        .child(el().key("host").size(80.0, 30.0).overlay_target("layer"))
    }

    let mut rt = Runtime::new(State::default(), view, (240.0, 120.0), Env::default());
    rt.frame(0.0);
    assert!(!used::keymap_used());
    assert!(!used::portal_used());
    assert!(!used::virtual_items_used());
    assert!(!used::after_presented_used());
    assert!(!used::frame_capture_used());

    let items = Rc::new(Items(Cell::new(1)));
    rt.update(|s, tx| {
        s.items = Some(items.clone());
        tx.instant();
        tx.focus("trigger", false);
        tx.after_presented(|s: &mut State, _, _| s.presented += 1);
        tx.capture_frame(|s: &mut State, result, _| {
            assert!(matches!(result, Err(rune::CaptureError::DeviceLost)));
            s.captured += 1;
        });
    });
    rt.frame(0.0);
    assert!(used::keymap_used());
    assert!(used::portal_used());
    assert!(used::virtual_items_used());
    assert!(used::after_presented_used());
    assert!(used::frame_capture_used());
    assert!(rt.portal_warnings().is_empty());
    let contains = |rt: &Runtime<State>, key: &str| {
        rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
    };
    assert!(contains(&rt, "flyout"));
    assert!(contains(&rt, "item-1"));
    assert!(rt.is_action_available("save"));
    assert!(rt.keymap().is_none());
    rt.update(|_, tx| tx.dispatch_action("save"));
    let capture = rt.core_mut().take_frame_captures();
    assert_eq!(capture.len(), 1);
    rt.core_mut().answer_frame_capture(capture[0].id, Err(rune::CaptureError::DeviceLost));
    let pending = rt.core_mut().take_after_presented();
    assert_eq!(pending.len(), 1);
    rt.core_mut().answer_after_presented(pending[0], rune::PresentedOutcome::Presented(None));
    rt.frame(0.0);
    assert_eq!(rt.state.actions, 1);
    assert_eq!(rt.state.presented, 1);
    assert_eq!(rt.state.captured, 1);

    items.0.set(2);
    rt.frame(1.0 / 60.0);
    assert!(contains(&rt, "item-2"));
    assert!(!contains(&rt, "item-1"));
}

fn run_child_case(case: &str) {
    assert!(
        !layer_effects_registered(),
        "fresh child process for `{case}` must start with LAYER_EFFECTS_HOOK unregistered"
    );
    if let Some(&(_, build, used)) = TEXT_CASES.iter().find(|(name, _, _)| *name == case) {
        return run_optional_text_case(build, used);
    }
    match case {
        "flat" => run_flat_case(),
        "optional_builders" => run_optional_builders_case(),
        "late_keymap" => run_late_keymap_case(),
        "late_handlers" => run_late_handlers_case(),
        "effect_backdrop" => run_effect_case(case, |e| e.effect_backdrop(true)),
        "effect_bleed" => run_effect_case(case, |e| e.effect_bleed(4.0)),
        "effect_backdrop_bounded" => run_effect_case(case, |e| e.effect_backdrop_bounded(true)),
        "effect_backdrop_rect" => {
            run_effect_case(case, |e| e.effect_backdrop_rect([0.0, 0.0, 60.0, 30.0]))
        }
        "effect_backdrop_coalesce" => run_effect_case(case, |e| e.effect_backdrop_coalesce(true)),
        "effect_applies_opacity" => run_effect_case(case, |e| e.effect_applies_opacity(false)),
        "effect_data" => run_effect_case(case, |e| e.effect_data([1.0, 2.0, 3.0, 4.0])),
        "effect_fallback" => run_effect_case(case, |e| e.effect_fallback(Color::WHITE)),
        "effect_fallback_border" => {
            run_effect_case(case, |e| e.effect_fallback_border(1.0, Color::BLACK))
        }
        "press_toggle_fade" => run_press_toggle_fade_case(),
        "focus_text_input_in_scroll_click" => run_focus_text_input_in_scroll_click_case(),
        "focus_text_input_in_scroll_animated" => run_focus_text_input_in_scroll_animated_case(),
        "erased_menu_separator" => {
            let _ = ErasedMenuItem::separator();
            assert!(
                !layer_effects_registered(),
                "ErasedMenuItem::separator must keep LAYER_EFFECTS_HOOK unregistered"
            );
        }
        other => {
            let (_, trigger) = REGISTER_CASES
                .iter()
                .find(|(name, _)| *name == other)
                .unwrap_or_else(|| panic!("unknown layer hook isolation case: {other}"));
            trigger();
            assert!(
                layer_effects_registered(),
                "isolated case `{other}` must register LAYER_EFFECTS_HOOK"
            );
        }
    }
}

#[test]
fn layer_effects_hook_isolation_matrix() {
    if let Some(case) = rune::env::var(CHILD_ENV) {
        run_child_case(&case);
        return;
    }

    let scenario_cases = [
        "flat",
        "optional_builders",
        "late_keymap",
        "late_handlers",
        "effect_backdrop",
        "effect_bleed",
        "effect_backdrop_bounded",
        "effect_backdrop_rect",
        "effect_backdrop_coalesce",
        "effect_applies_opacity",
        "effect_data",
        "effect_fallback",
        "effect_fallback_border",
        "press_toggle_fade",
        "focus_text_input_in_scroll_click",
        "focus_text_input_in_scroll_animated",
        "erased_menu_separator",
    ];
    let exe = std::env::current_exe().expect("current test executable path");
    for case in scenario_cases
        .into_iter()
        .chain(TEXT_CASES.iter().map(|(name, _, _)| *name))
        .chain(REGISTER_CASES.iter().map(|(name, _)| *name))
    {
        let output = Command::new(&exe)
            .arg("--exact")
            .arg("layer_effects_hook_isolation_matrix")
            .arg("--nocapture")
            .env(CHILD_ENV, case)
            .output()
            .unwrap_or_else(|e| panic!("failed to spawn child process for `{case}`: {e}"));
        assert!(
            output.status.success(),
            "isolated case `{case}` failed ({:?})\n--- stdout ---\n{}\n--- stderr ---\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }
}
