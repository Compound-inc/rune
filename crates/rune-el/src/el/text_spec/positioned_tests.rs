use super::TextSpec;
use crate::text::PositionedText;

#[test]
fn positioned_content_survives_late_assignment_and_clearing() {
    let base = TextSpec::new("plain".into());
    assert!(base.positioned().is_none());
    assert_eq!(base.content_str(), "plain");
    assert!(base.cold.is_empty());

    let text = "café שלום";
    let page = PositionedText::new(text, vec![[0.0, 0.0, 8.0, 12.0]; text.chars().count()]);
    let mut direct = base.clone();
    direct.cold.positioned = Some(page.clone());
    assert_eq!(direct.content_str(), text);
    assert_eq!(direct.as_text_input(1.0, false).content, text);
    assert_eq!(direct.content_bytes(), text.as_bytes());

    let built = TextSpec::new_positioned(page);
    assert!(direct.content_eq(&built));
    direct.cold.positioned = None;
    assert!(direct.content_eq(&base));
    assert_eq!(built.as_text_input_with(None, 1.25).content, text);
    assert!(base.cold.is_empty());
}
