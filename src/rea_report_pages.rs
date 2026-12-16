pub(crate) const PAGE_BYTES: usize = 6000;

pub(crate) fn count(text: &str) -> usize {
    text.len().div_ceil(PAGE_BYTES).max(1)
}

pub(crate) fn page(text: &str, index: usize) -> Option<&str> {
    if text.is_empty() { return (index == 0).then_some(""); }
    let start = index.checked_mul(PAGE_BYTES).filter(|start| *start < text.len())?;
    let end = start.saturating_add(PAGE_BYTES).min(text.len());
    Some(&text[text.floor_char_boundary(start)..text.floor_char_boundary(end)])
}

#[test]
fn every_byte_is_preserved_across_unicode_page_boundaries() {
    for prefix in [0, 5997, 5998, 5999, 6000, 6001] {
        let text = format!("{}{}", "a".repeat(prefix), "🗒️á".repeat(2000));
        let restored: String = (0..count(&text)).map(|index| page(&text, index).unwrap()).collect();
        assert_eq!(restored, text);
        assert!(page(&text, count(&text)).is_none());
    }
    assert_eq!(page("", 0), Some(""));
    assert_eq!(page("", 1), None);
    assert!(page("test", usize::MAX).is_none());
}
