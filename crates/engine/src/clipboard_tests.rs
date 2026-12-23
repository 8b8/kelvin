use crate::clipboard::{Clipboard, ClipboardMimeData, KICAD_MIME_TYPE};

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|row| row.iter().map(|cell| cell.to_string()).collect()).collect()
}

fn round_trip(data: &[Vec<String>]) -> Option<Vec<Vec<String>>> {
    let mut clipboard = Clipboard::default();
    clipboard.save_tabular_data(data);
    clipboard.get_tabular_data()
}

fn entry(mime_type: &str, data: &[u8]) -> ClipboardMimeData {
    ClipboardMimeData { mime_type: mime_type.to_string(), data: data.to_vec() }
}

fn saved(text: &str, mime_data: &[ClipboardMimeData]) -> Vec<u8> {
    let mut clipboard = Clipboard::default();
    clipboard.save(text, mime_data);
    clipboard.get_utf8()
}

#[test]
fn tabular_save_cases() {
    let cases: [(&str, fn()); 7] = [("save_tabular_data_simple_grid", || {
                let data = grid(&[&["A1", "B1", "C1"], &["A2", "B2", "C2"], &["A3", "B3", "C3"]]);
                assert_eq!(round_trip(&data), Some(data));
                        }),
        ("save_tabular_data_empty_grid", || {
                assert_eq!(round_trip(&[]), None);
                        }),
        ("save_tabular_data_single_cell", || {
                let retrieved = round_trip(&grid(&[&["OnlyCell"]])).unwrap();
                assert_eq!((retrieved.len(), retrieved[0].len()), (1, 1));
                assert_eq!(retrieved[0][0], "OnlyCell");
                        }),
        ("save_tabular_data_with_commas", || {
                let data = grid(&[&["Value, with comma", "Normal"], &["Another, comma", "Also normal"]]);
                assert_eq!(round_trip(&data), Some(data));
                        }),
        ("save_tabular_data_with_quotes", || {
                let data = grid(&[&["\"Quoted value\"", "Normal"], &["Value with \"inner\" quotes", "Plain"]]);
                assert_eq!(round_trip(&data).unwrap().len(), data.len());
                        }),
        ("save_tabular_data_with_newlines_splits_the_rows_as_rapidcsv_does_without_quoted_line_breaks", || {
                let data = grid(&[&["Line1\nLine2", "Normal"], &["Single line", "Another\nmultiline"]]);
                assert_eq!(round_trip(&data).unwrap().len(), 4);
                        }),
        ("save_tabular_data_irregular_grid", || {
                let data = grid(&[&["A1", "B1", "C1", "D1"], &["A2", "B2"], &["A3", "B3", "C3"]]);
                let retrieved = round_trip(&data).unwrap();
                assert_eq!(retrieved.len(), data.len());
                for (row, original) in retrieved.iter().zip(&data) {
                    assert_eq!(&row[..original.len()], &original[..]);
                }
                        }),
    ];
    crate::test_ref::run_cases(&cases);
}

#[test]
fn get_tabular_data_from_clipboard_invalid_data() {
    let mut clipboard = Clipboard::default();
    clipboard.save("This is not tabular data\nJust some text", &[]);
    assert_eq!(clipboard.get_tabular_data(), Some(grid(&[&["This is not tabular data"], &["Just some text"]])));
}

#[test]
fn clipboard_mime_cases() {
    let cases: [(&str, fn()); 8] = [("save_clipboard_with_mime_data_empty_mime_data_falls_back", || {
                let text = "Fallback test with empty MIME data";
                assert_eq!(saved(text, &[]), text.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_kicad_format", || {
                let kicad = "KiCad native format data";
                assert_eq!(saved("Plain text representation", &[entry(KICAD_MIME_TYPE, kicad.as_bytes())]), kicad.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_multiple_mime_types", || {
                let kicad = "KiCad data for clipboard";
                let mime = [entry(KICAD_MIME_TYPE, kicad.as_bytes()), entry("image/svg+xml", b"<svg></svg>"), entry("image/png", b"\x89PNG\r\n")];
                assert_eq!(saved("Text for clipboard", &mime), kicad.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_no_kicad_format", || {
                let text = "Text for clipboard without kicad format";
                assert_eq!(saved(text, &[entry("image/svg+xml", b"<svg></svg>")]), text.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_utf8_in_kicad_format", || {
                let kicad = "KiCad data with UTF8: 你好世界 🔧";
                assert_eq!(saved("Plain text", &[entry(KICAD_MIME_TYPE, kicad.as_bytes())]), kicad.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_s_expression_round_trip", || {
                let expression = "(kicad_sch (version 20231120) (generator \"eeschema\")\n  (symbol (lib_id \"Device:R\") (at 100.33 50.8 0)\n    (property \"Reference\" \"R1\" (at 101.6 49.53 0))\n    (property \"Value\" \"10kΩ\" (at 101.6 52.07 0))\n  )\n)\n";
                let retrieved = saved(expression, &[entry(KICAD_MIME_TYPE, expression.as_bytes())]);
                assert_eq!(retrieved.len(), expression.len());
                assert_eq!(retrieved, expression.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_empty_data_skipped", || {
                let text = "Text with empty MIME entries";
                let mut clipboard = Clipboard::default();
                clipboard.save(text, &[entry("application/empty", b""), entry(KICAD_MIME_TYPE, text.as_bytes())]);
                assert_eq!(clipboard.custom.len(), 1);
                assert_eq!(clipboard.get_utf8(), text.as_bytes());
                        }),
        ("save_clipboard_with_mime_data_png_handled_as_bitmap", || {
                let text = "Text with PNG data";
                let minimal_png: [u8; 67] = [
                    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
                    0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
                    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
                ];
                assert_eq!(saved(text, &[entry("image/png", &minimal_png), entry(KICAD_MIME_TYPE, text.as_bytes())]), text.as_bytes());
                        }),
    ];
    crate::test_ref::run_cases(&cases);
}







