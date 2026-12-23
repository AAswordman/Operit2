#![cfg(feature = "full")]

use operit_util::DocumentConversionUtil::DocumentConversionUtil;

/// Checks mapped Chinese glyphs and page order against the published white paper.
#[test]
fn reads_chinese_white_paper_in_page_order() {
    let bytes = std::fs::read("../../../../docs/Operit2技术白皮书.pdf").unwrap();
    let text = DocumentConversionUtil::extractText(&bytes, "pdf").unwrap();
    let pages: Vec<_> = text.split("[Page ").skip(1).collect();
    assert_eq!(pages.len(), 12);
    assert!(pages[0].starts_with("1]\n"));
    assert!(pages[0].contains("技术白皮书"), "{}", pages[0]);
    assert!(pages[1].contains("人的设备越来越多"), "{}", pages[1]);
    assert!(pages[11].starts_with("12]\n"));
}
