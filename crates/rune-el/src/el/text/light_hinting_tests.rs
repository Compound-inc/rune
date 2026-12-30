use super::*;
use crate::Direction;

#[test]
fn light_hinting_is_cold_and_survives_clones_and_bidi_isolates() {
    let plain = text("abc");
    assert!(plain.text.as_ref().unwrap().cold.is_empty());
    let fit = plain.clone().light_hinting();
    assert!(plain.text.as_ref().unwrap().cold.is_empty());
    assert!(fit.text.as_ref().unwrap().cold.light_hinting());

    let isolated = fit.clone().isolate(0..3, Direction::Ltr);
    let mut copy = isolated
        .text
        .as_ref()
        .unwrap()
        .clone_with_isolates(None)
        .unwrap();
    assert!(copy.cold.light_hinting());
    assert!(!copy.cold.no_drag_selection());
    for disabled in [true, false] {
        copy.cold.set_no_drag_selection(disabled);
        assert_eq!(copy.cold.no_drag_selection(), disabled);
        assert!(copy.cold.light_hinting());
    }
    assert!(fit.text.as_ref().unwrap().cold.rare.is_empty());
    assert!(el().light_hinting().text.is_none());
}
