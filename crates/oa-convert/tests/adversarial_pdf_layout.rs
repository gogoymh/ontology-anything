//! Counterexamples to the PDF layout pass (OA-32): pages built with exact text positions
//! that once came out as a false table, a broken table, or columns read across.

mod fixtures;

use oa_convert::{convert_as, Format};

fn page_text(items: &[(f64, f64, f64, &str)]) -> String {
    let doc = convert_as(&fixtures::pdf_placed(items), Format::Pdf).expect("pdf converts");
    doc.segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A three-column table: a header and three body rows.
fn table_rows(middle: &str) -> Vec<(f64, f64, f64, &str)> {
    let mut v = Vec::new();
    for (i, row) in [
        ["Region", "Owner", "Status"],
        ["North", middle, "Open"],
        ["South", "Bob Lee", "Closed"],
        ["East", "Cara Kim", "Open"],
    ]
    .into_iter()
    .enumerate()
    {
        let y = 700.0 - 18.0 * i as f64;
        for (k, cell) in row.into_iter().enumerate() {
            v.push((72.0 + 140.0 * k as f64, y, 10.0, cell));
        }
    }
    v
}

#[test]
fn simple_table_keeps_columns_and_rows() {
    let text = page_text(&table_rows("Ann Park"));
    for row in [
        "Region | Owner | Status",
        "North | Ann Park | Open",
        "South | Bob Lee | Closed",
        "East | Cara Kim | Open",
    ] {
        assert!(text.contains(row), "missing table row {row:?} in:\n{text}");
    }
}

#[test]
fn table_with_dash_placeholder_cell_still_extracts_as_table() {
    for dash in ["-", "\u{2013}", "\u{2014}"] {
        let text = page_text(&table_rows(dash));
        let line = format!("North | {dash} | Open");
        for row in [
            "Region | Owner | Status",
            line.as_str(),
            "South | Bob Lee | Closed",
            "East | Cara Kim | Open",
        ] {
            assert!(text.contains(row), "missing table row {row:?} in:\n{text}");
        }
    }
}

#[test]
fn narrow_two_column_prose_is_not_misread_as_table() {
    let left = [
        "Morning crew opens",
        "the north gate",
        "before seven sharp",
        "every single weekday.",
    ];
    let right = [
        "Evening crew inspects",
        "every cargo bay",
        "and locks doors",
        "before midnight arrives.",
    ];
    let mut items = vec![(72.0, 720.0, 14.0, "Harbour Shift Notes")];
    for (i, (l, r)) in left.iter().zip(right.iter()).enumerate() {
        let y = 690.0 - 13.0 * i as f64;
        items.push((72.0, y, 10.0, l));
        items.push((200.0, y, 10.0, r));
    }
    let text = page_text(&items);
    let flat = squeeze(&text);
    assert!(
        !text.contains(" | ")
            && flat.contains("Morning crew opens the north gate before seven sharp every single weekday. Evening crew inspects every cargo bay and locks doors before midnight arrives."),
        "two-column prose was misread as a table or interleaved across columns:\n{text}"
    );
}

#[test]
fn two_columns_with_title_and_aligned_paragraph_break_keep_column_order() {
    let left = [
        [
            "Left column first paragraph opens the morning survey.",
            "It records river flow and silt levels accurately.",
        ],
        [
            "Left column second paragraph continues the morning log.",
            "Volunteers check the upper weir every Friday.",
        ],
    ];
    let right = [
        [
            "Right column first paragraph reviews evening work.",
            "It summarizes warehouse deliveries after sunset.",
        ],
        [
            "Right column second paragraph finishes evening notes.",
            "Night guards verify the gate seals at midnight.",
        ],
    ];
    let mut items = vec![(
        72.0,
        720.0,
        16.0,
        "Quarterly Field Survey Report Covering Northern and Southern Basins",
    )];
    for (p, top) in [(0usize, 690.0), (1, 636.0)] {
        for (i, (l, r)) in left[p].iter().zip(right[p].iter()).enumerate() {
            let y = top - 13.0 * i as f64;
            items.push((50.0, y, 9.0, l));
            items.push((320.0, y, 9.0, r));
        }
    }
    let text = page_text(&items);
    let pos = |s: &str| {
        text.find(s)
            .unwrap_or_else(|| panic!("missing {s:?} in:\n{text}"))
    };
    let (l1, l2, r1, r2) = (
        pos("Left column first"),
        pos("Left column second"),
        pos("Right column first"),
        pos("Right column second"),
    );
    assert!(
        pos("Quarterly Field") < l1 && l1 < l2 && l2 < r1 && r1 < r2,
        "XY-cut sliced horizontally through the two columns (Left P1 -> Right P1 -> Left P2):\n{text}"
    );
}
