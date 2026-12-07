//! Every format, built in memory, converted back into located segments.

mod fixtures;

use oa_convert::{convert, sniff, Content, Format, Locator, Role};

fn texts(doc: &oa_convert::Document) -> Vec<(String, String)> {
    doc.segments
        .iter()
        .filter_map(|s| s.as_text().map(|t| (s.locator.describe(), t.to_string())))
        .collect()
}

#[test]
fn pdf_pages_keep_their_numbers_and_scans_become_images() {
    let data = fixtures::pdf(&[
        Some(&[
            "Alice Park leads Project Atlas.",
            "Budget (draft) is approved.",
        ]),
        None,
        Some(&["Bob Lee reviews Atlas."]),
    ]);
    assert_eq!(sniff(&data), Some(Format::Pdf));
    let doc = convert(&data, None).unwrap();
    assert_eq!(doc.format, Format::Pdf);

    let p1 = &doc.segments[0];
    assert_eq!(
        p1.locator,
        Locator {
            page: Some(1),
            ..Locator::default()
        }
    );
    let t1 = p1.as_text().unwrap();
    assert!(t1.contains("Alice Park leads Project Atlas."), "{t1:?}");
    assert!(t1.contains("Budget (draft) is approved."), "{t1:?}");

    let p2 = &doc.segments[1];
    assert_eq!(p2.role, Role::Image);
    assert_eq!(p2.locator.page, Some(2));
    match &p2.content {
        Content::Image { mime, data } => {
            assert_eq!(mime, "image/png");
            assert!(data.starts_with(b"\x89PNG"));
        }
        other => panic!("expected an image, got {other:?}"),
    }

    let p3 = &doc.segments[2];
    assert_eq!(p3.locator.page, Some(3));
    assert!(p3.as_text().unwrap().contains("Bob Lee reviews Atlas."));
    assert!(doc.warnings.is_empty());
}

#[test]
fn pdf_blank_page_is_skipped_with_a_warning() {
    // A page whose only image is too small to be a scan.
    let mut data = fixtures::pdf(&[Some(&["Kept page."]), Some(&[])]);
    assert_eq!(sniff(&data), Some(Format::Pdf));
    let doc = convert(&data, None).unwrap();
    assert_eq!(doc.segments.len(), 1);
    assert!(
        doc.warnings.iter().any(|w| w.contains("page 2")),
        "{:?}",
        doc.warnings
    );

    data.truncate(40);
    assert!(convert(&data, None).is_err());
}

#[test]
fn docx_keeps_paragraph_index_and_headings() {
    let data = fixtures::docx(
        &[
            ("Heading1", "Overview"),
            ("", "Alice Park leads Project Atlas."),
            ("", ""),
            ("Heading2", "Team"),
            ("", "Bob Lee & Co. review it."),
        ],
        &[&["Name", "Role"], &["Alice", "Lead"]],
    );
    assert_eq!(sniff(&data), Some(Format::Docx));
    let doc = convert(&data, None).unwrap();
    let segs = &doc.segments;
    assert_eq!(segs[0].role, Role::Heading);
    assert_eq!(segs[0].level, Some(1));
    assert_eq!(segs[0].as_text(), Some("Overview"));
    assert_eq!(
        segs[1].locator,
        Locator {
            paragraph: Some(2),
            section: Some("Overview".into()),
            ..Locator::default()
        }
    );
    assert_eq!(segs[2].level, Some(2));
    assert_eq!(segs[3].as_text(), Some("Bob Lee & Co. review it."));
    assert_eq!(segs[3].locator.section.as_deref(), Some("Team"));
    assert_eq!(segs[4].role, Role::Table);
    assert_eq!(segs[4].as_text(), Some("Name | Role"));
    assert_eq!(segs[5].as_text(), Some("Alice | Lead"));
    assert_eq!(segs[5].locator.paragraph, Some(6));
}

#[test]
fn pptx_follows_presentation_order_and_reads_notes() {
    let data = fixtures::pptx(&[
        (
            &["Atlas kickoff", "Alice Park leads"],
            Some("Mention the budget."),
        ),
        (&["Timeline"], None),
    ]);
    assert_eq!(sniff(&data), Some(Format::Pptx));
    let doc = convert(&data, None).unwrap();
    assert_eq!(
        texts(&doc),
        vec![
            (
                "slide 1".to_string(),
                "Atlas kickoff\nAlice Park leads".to_string()
            ),
            (
                "slide 1, notes".to_string(),
                "Mention the budget.".to_string()
            ),
            ("slide 2".to_string(), "Timeline".to_string()),
        ]
    );
    assert_eq!(doc.segments[1].role, Role::Notes);
}

#[test]
fn xlsx_renders_rows_as_csv_with_sheet_and_range() {
    let data = fixtures::xlsx(&[
        (
            "People",
            &[
                &["name", "team", "age"],
                &["Alice Park", "Atlas, core", "34"],
                &["Bob Lee", "Atlas", ""],
            ],
        ),
        ("Empty", &[]),
        ("Budget", &[&["item", "usd"], &["GPU", "1200.5"]]),
    ]);
    assert_eq!(sniff(&data), Some(Format::Xlsx));
    let doc = convert(&data, None).unwrap();
    assert_eq!(
        texts(&doc),
        vec![
            (
                "People!A1:C3".to_string(),
                "name,team,age\nAlice Park,\"Atlas, core\",34\nBob Lee,Atlas,".to_string()
            ),
            (
                "Budget!A1:B2".to_string(),
                "item,usd\nGPU,1200.5".to_string()
            ),
        ]
    );
    assert!(doc.segments.iter().all(|s| s.role == Role::Table));
}

#[test]
fn xlsx_splits_long_sheets_into_ranges() {
    let rows: Vec<Vec<String>> = (1..=120)
        .map(|i| vec![format!("row{i}"), i.to_string()])
        .collect();
    let refs: Vec<Vec<&str>> = rows
        .iter()
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    let slices: Vec<&[&str]> = refs.iter().map(Vec::as_slice).collect();
    let doc = convert(&fixtures::xlsx(&[("Big", &slices)]), None).unwrap();
    let ranges: Vec<String> = doc
        .segments
        .iter()
        .map(|s| s.locator.cell_range.clone().unwrap())
        .collect();
    assert_eq!(ranges, vec!["A1:B50", "A51:B100", "A101:B120"]);
}

#[test]
fn epub_reads_spine_chapters() {
    let data = fixtures::epub(
        "Atlas Book",
        &[
            ("Origins", &["Alice Park founded Atlas."]),
            ("Growth", &["Bob Lee joined &amp; stayed."]),
        ],
    );
    assert_eq!(sniff(&data), Some(Format::Epub));
    let doc = convert(&data, None).unwrap();
    assert_eq!(doc.title.as_deref(), Some("Atlas Book"));
    assert_eq!(
        texts(&doc),
        vec![
            (
                "chapter 1, Origins".to_string(),
                "Origins\nAlice Park founded Atlas.".to_string()
            ),
            (
                "chapter 2, Growth".to_string(),
                "Growth\nBob Lee joined &amp; stayed.".to_string()
            ),
        ]
    );
}

#[test]
fn eml_headers_body_and_attachments() {
    let data = fixtures::eml().into_bytes();
    assert_eq!(sniff(&data), Some(Format::Eml));
    let doc = convert(&data, None).unwrap();
    assert_eq!(doc.title.as_deref(), Some("Q4 roadmap – Atlas"));
    let t = texts(&doc);
    assert_eq!(t[0].0, "headers");
    assert_eq!(
        t[0].1,
        "From: Alice Park <alice@example.com>\nTo: Bob Lee <bob@example.com>\nCc: 한국 <kr@example.com>\nDate: Mon, 7 Dec 2026 09:00:00 +0000\nSubject: Q4 roadmap – Atlas"
    );
    assert_eq!(
        t[1],
        (
            "body".to_string(),
            "Alice Park leads Project Atlas. The café launch is set for January.".to_string()
        )
    );
    assert_eq!(
        t[2],
        (
            "attachments".to_string(),
            "Attachments: plan.pdf".to_string()
        )
    );
}

#[test]
fn eml_html_only_body_is_stripped() {
    let mail = "From: a@example.com\r\nSubject: hi\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\nPGgxPkhlbGxvPC9oMT48cD5Xb3JsZCAmYW1wOyBtb3JlPC9wPg==\r\n";
    let doc = convert(mail.as_bytes(), None).unwrap();
    assert_eq!(doc.segments[1].as_text(), Some("Hello\nWorld & more"));
}

#[test]
fn unknown_inputs_are_refused() {
    assert_eq!(sniff(b"just some text"), None);
    assert_eq!(sniff(&fixtures::zip_of(&[("a.txt", "x".into())])), None);
    assert!(matches!(
        convert(b"just some text", None),
        Err(oa_convert::Error::Unsupported)
    ));
    assert_eq!(Format::from_extension("XLSX"), Some(Format::Xlsx));
    assert_eq!(
        Format::from_mime("application/pdf; charset=binary"),
        Some(Format::Pdf)
    );
}

#[test]
fn segments_serialize_with_locators() {
    let doc = convert(&fixtures::pptx(&[(&["Hi"], None)]), None).unwrap();
    let v = serde_json::to_value(&doc).unwrap();
    assert_eq!(v["format"], "pptx");
    assert_eq!(v["segments"][0]["locator"]["slide"], 1);
    assert_eq!(v["segments"][0]["type"], "text");
    assert_eq!(v["segments"][0]["text"], "Hi");
}
