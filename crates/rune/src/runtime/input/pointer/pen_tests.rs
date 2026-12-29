use crate::el::PointerTelemetry;
use crate::{Drag, Env, Phase, PointerKind, PointerMetrics, Runtime, TouchEvent, TouchPhase, el};
use rune_host::window::helpers::touch_core_at;
use winit::dpi::PhysicalPosition;
use winit::event::{DeviceId, Touch, TouchPhase as HostPhase};

#[derive(Default)]
struct State {
    contacts: Vec<TouchEvent>,
    drags: Vec<(Phase, u64, PointerKind, bool)>,
}

fn pen(rt: &mut Runtime<State>, id: u64, phase: HostPhase, x: f64, pressure: f32, time: f64) {
    let contact = Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(x, 40.),
        force: None,
        id,
    };
    let metrics = PointerMetrics::new().with_pressure(pressure).with_eraser(id == 12);
    let (core, mut app) = rt.split_mut();
    core.with_pointer_telemetry(PointerTelemetry::pen(id, Some(metrics)), |rt| {
        touch_core_at(rt, &mut app, &contact, time);
    });
}

#[test]
fn pens_keep_separate_capture_and_pressure_on_a_raw_surface() {
    use HostPhase::*;
    let mut rt = Runtime::new(
        State::default(),
        |_, _| el().size(200., 200.).child(
            el().key("canvas").size(200., 200.).on_touch(|s: &mut State, ev, _| {
                s.contacts.push(ev);
                true
            }),
        ),
        (200., 200.), Env::new(true, 1.),
    );
    rt.frame(0.);
    pen(&mut rt, 11, Started, 10., 0.2, 0.);
    pen(&mut rt, 12, Started, 90., 0.7, 0.);
    pen(&mut rt, 11, Moved, 15., 0.3, 0.01);
    pen(&mut rt, 12, Moved, 95., 0.8, 0.01);
    rt.frame(0.016);
    pen(&mut rt, 11, Cancelled, 15., 0., 0.02);
    pen(&mut rt, 11, Cancelled, 15., 0., 0.02);
    pen(&mut rt, 12, Moved, 105., 0.9, 0.02);
    pen(&mut rt, 12, Ended, 105., 0., 0.03);
    rt.frame(0.016);
    let got: Vec<_> = rt.state.contacts.iter().map(|event| {
        assert_eq!(event.pointer_kind(), PointerKind::Pen);
        let metrics = event.metrics().unwrap();
        assert_eq!(metrics.eraser, event.pointer_id() == 12);
        (event.pointer_id(), event.phase, event.x, metrics.pressure.unwrap())
    }).collect();
    assert_eq!(got, [
        (11, TouchPhase::Started, 10., 0.2),
        (12, TouchPhase::Started, 90., 0.7),
        (11, TouchPhase::Moved, 15., 0.3),
        (12, TouchPhase::Moved, 95., 0.8),
        (11, TouchPhase::Cancelled, 15., 0.),
        (12, TouchPhase::Moved, 105., 0.9),
        (12, TouchPhase::Ended, 105., 0.),
    ]);
    assert!(!rt.touching());
}

#[test]
fn a_pen_drag_on_a_regular_control_keeps_hover_semantics() {
    use HostPhase::*;
    let mut rt = Runtime::new(
        State::default(),
        |_, _| el().size(200., 200.).child(
            el().key("button").size(200., 200.).on_drag(|s: &mut State, d: &mut Drag, _| {
                s.drags.push((d.phase, d.pointer_id(), d.pointer_kind(), d.touch()));
            }),
        ),
        (200., 200.), Env::new(true, 1.),
    );
    rt.frame(0.);
    pen(&mut rt, 11, Started, 10., 0.2, 0.);
    pen(&mut rt, 11, Moved, 50., 0.6, 0.01);
    pen(&mut rt, 11, Ended, 50., 0., 0.02);
    rt.frame(0.016);
    assert_eq!(rt.state.drags, [Phase::Down, Phase::Move, Phase::Up]
        .map(|phase| (phase, 11, PointerKind::Pen, false)));
}
