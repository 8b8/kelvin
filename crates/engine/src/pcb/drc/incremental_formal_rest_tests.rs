use super::*;

fn there_and_back(about: &str, path: &PathBuf, edits: &[Value]) -> Vec<Step> {
    let history = ["undo", "redo"].into_iter().flat_map(|command| std::iter::repeat_n(json!(command), edits.len()));
    let mut steps = agree(about, path, &edits.iter().cloned().chain(history).collect::<Vec<_>>());
    steps.truncate(edits.len());
    steps
}

fn mask_head() -> String {
    HEAD.replace("(25 \"Edge.Cuts\" user)", "(1 \"F.Mask\" user) (25 \"Edge.Cuts\" user)").replace("(pad_to_mask_clearance 0)", "(pad_to_mask_clearance 1.0)")
}

fn mask_pad(n: u32, at: (f64, f64), layers: &str, net: &str) -> String {
    format!(
        "  (footprint \"X\" (layer \"F.Cu\") (uuid \"{}\") (at {} {})\n    (property \"Reference\" \"J{n}\" (at 0 -3 0) (layer \"F.SilkS\") (uuid \"{}\") (effects (font (size 1 1) (thickness 0.15))))\n    (pad \"1\" smd rect (at 0 0) (size 2 2) (layers {layers}) {net} (uuid \"{}\"))\n  )\n",
        item_id(n),
        at.0,
        at.1,
        item_id(n + 1),
        item_id(n + 2)
    )
}

fn bridges(steps: &[Step]) -> Vec<usize> {
    steps.iter().map(|step| step.order.iter().filter(|row| row.starts_with("SoldermaskBridge ")).count()).collect()
}

#[test]
#[ignore = "release: a pad whose mask opening met nothing is tested again when a track of another net arrives beside it, leaves, or the pad goes to it"]
fn mask_bridges_of_a_quiet_pad_follow_a_track_that_arrives_and_leaves() {
    let items = format!("{OUTLINE}{}{}{}", mask_pad(201, (100.0, 100.0), "\"F.Cu\" \"F.Mask\"", "(net 1 \"A\")"), plain_track(211, (90.0, 110.0), (110.0, 110.0), 2), mask_pad(221, (150.0, 120.0), "\"F.Cu\" \"F.Mask\"", "(net 1 \"A\")"));
    let path = synthetic_on("mask-arrive", &mask_head(), &items);
    let track = item_id(211);
    let edits = [moves(&track, "0mm", "-8.5mm"), moves(&track, "0mm", "8.5mm"), moves(&item_id(201), "0mm", "8.5mm"), deletes(&item_id(201))];
    let steps = there_and_back("mask arrive", &path, &edits);
    all_updated("mask arrive", &steps);
    assert_eq!(bridges(&steps), [1, 0, 1, 0]);
}

#[test]
#[ignore = "release: the bridge findings of an aperture over two nets follow which tracks cross it, replaying the quiet items far from the edit"]
fn mask_bridges_of_an_aperture_follow_the_tracks_that_cross_it() {
    let items = format!(
        "{OUTLINE}{}{}{}{}",
        mask_pad(231, (100.0, 100.0), "\"F.Mask\"", ""),
        plain_track(241, (90.0, 99.5), (110.0, 99.5), 1),
        plain_track(242, (90.0, 100.5), (110.0, 100.5), 2),
        plain_track(243, (150.0, 130.0), (160.0, 130.0), 1)
    );
    let path = synthetic_on("mask-aperture", &mask_head(), &items);
    let second = item_id(242);
    let edits = [moves(&second, "0mm", "10mm"), moves(&item_id(243), "1mm", "0mm"), moves(&second, "0mm", "-10mm"), moves(&item_id(243), "-1mm", "0mm"), sets(&second, "Net", json!("A")), sets(&second, "Net", json!("B"))];
    let steps = there_and_back("mask aperture", &path, &edits);
    all_updated("mask aperture", &steps);
    let found = bridges(&steps);
    assert_eq!(found[0], 0, "{found:?}");
    assert!(found[2] > 0 && found[3] == found[2] && found[4] == 0 && found[5] == found[2], "{found:?}");
}

#[test]
#[ignore = "release: a quiet pad is tested against a zone again when the zone's fill changes"]
fn mask_bridges_of_a_quiet_pad_follow_a_zone_that_grows_beside_it() {
    let zone = "  (zone (net 2) (net_name \"B\") (layer \"F.Cu\") (uuid \"22222222-0000-4000-8000-000000000251\") (hatch edge 0.5)\n    (connect_pads (clearance 0.2)) (min_thickness 0.25) (filled_areas_thickness no)\n    (fill yes (thermal_gap 0.5) (thermal_bridge_width 0.5))\n    (polygon (pts (xy 120 95) (xy 140 95) (xy 140 115) (xy 120 115))))\n";
    let items = format!("{OUTLINE}{zone}{}", mask_pad(261, (100.0, 100.0), "\"F.Cu\" \"F.Mask\"", "(net 1 \"A\")"));
    let path = synthetic_on("mask-zone", &mask_head(), &items);
    let id = "22222222-0000-4000-8000-000000000251";
    let corner = |index: u32, x: f64, y: f64| json!({ "command": "board_item.move_point", "args": { "id": format!("id:{id}"), "point": index, "to": [(x * 1e6) as i64, (y * 1e6) as i64] } });
    let edits = [json!([corner(0, 95.0, 95.0), corner(3, 95.0, 115.0)]), json!([corner(0, 120.0, 95.0), corner(3, 120.0, 115.0)])];
    let steps = there_and_back("mask zone", &path, &edits);
    all_updated("mask zone", &steps);
    assert_eq!(bridges(&steps), [1, 0]);
}

#[test]
#[ignore = "release: an aperture moved from empty copper onto a track and a zone is tested against the zone, whose fill the move leaves alone"]
fn mask_bridges_of_a_moved_aperture_find_the_zone_it_arrives_on() {
    let zone = "  (zone (net 2) (net_name \"B\") (layer \"F.Cu\") (uuid \"22222222-0000-4000-8000-000000000271\") (hatch edge 0.5)\n    (connect_pads (clearance 0.2)) (min_thickness 0.25) (filled_areas_thickness no)\n    (fill yes (thermal_gap 0.5) (thermal_bridge_width 0.5))\n    (polygon (pts (xy 120 95) (xy 140 95) (xy 140 115) (xy 120 115))))\n";
    let opening = format!("  (gr_rect (start 99 99) (end 101 101) (stroke (width 0.1) (type solid)) (fill yes) (layer \"F.Mask\") (uuid \"{}\"))\n", item_id(281));
    let items = format!("{OUTLINE}{zone}{opening}{}", plain_track(291, (110.0, 100.0), (118.0, 100.0), 1));
    let path = synthetic_on("mask-moved", &mask_head(), &items);
    let pad = item_id(281);
    let edits = [moves(&pad, "18.5mm", "0mm"), moves(&pad, "-18.5mm", "0mm")];
    let steps = there_and_back("mask moved", &path, &edits);
    all_updated("mask moved", &steps);
    let found = bridges(&steps);
    assert!(found[0] > 0 && found[1] == 0, "{found:?}");
}

fn silk_head() -> String {
    mask_head().replace("(1 \"F.Mask\" user)", "(1 \"F.Mask\" user) (5 \"F.SilkS\" user)")
}

fn silk_line(n: u32, from: (f64, f64), to: (f64, f64)) -> String {
    format!("  (gr_line (start {} {}) (end {} {}) (stroke (width 0.2) (type solid)) (layer \"F.SilkS\") (uuid \"{}\"))\n", from.0, from.1, to.0, to.1, item_id(n))
}

fn silk_findings(steps: &[Step]) -> Vec<usize> {
    steps.iter().map(|step| step.order.iter().filter(|row| row.starts_with("Silk")).count()).collect()
}

#[test]
#[ignore = "release: a silk line that moves onto a pad and away again is found and lost, with the other silk findings carried"]
fn silk_findings_follow_a_line_that_moves_while_others_stay() {
    let items = format!("{OUTLINE}{}{}{}{}", mask_pad(301, (100.0, 100.0), "\"F.Cu\" \"F.Mask\"", "(net 1 \"A\")"), silk_line(311, (99.0, 110.0), (101.0, 110.0)), silk_line(312, (140.0, 100.0), (150.0, 100.0)), silk_line(313, (145.0, 99.0), (145.0, 101.0)));
    let path = synthetic_on("silk-line", &silk_head(), &items);
    let line = item_id(311);
    let edits = [moves(&line, "0mm", "-10mm"), moves(&item_id(312), "0mm", "0.1mm"), moves(&line, "0mm", "10mm")];
    let steps = there_and_back("silk line", &path, &edits);
    all_updated("silk line", &steps);
    let found = silk_findings(&steps);
    assert!(found[0] > found[2] && found[1] == found[0], "{found:?}");
}

#[test]
#[ignore = "release: a silk line over a pad whose unused copper layers are removed is found once a track connects the pad, which the edit leaves alone"]
fn silk_findings_follow_a_pad_that_a_new_track_flashes() {
    let pad = "(pad \"1\" thru_hole circle (at 0 0) (size 4 4) (drill 0.5) (layers \"*.Cu\") (remove_unused_layers yes) (keep_end_layers no) (net 1 \"A\") (uuid \"22222222-0000-4000-8000-000000000323\"))";
    let footprint = edge_pad_footprint(321, (100.0, 100.0), pad);
    let track = plain_track(331, (110.0, 100.0), (120.0, 100.0), 1);
    let items = format!("{OUTLINE}{footprint}{track}{}", silk_line(341, (98.5, 99.0), (98.5, 101.0)));
    let path = synthetic_on("silk-flash", &silk_head(), &items);
    with_rules(&path, "(version 1)\n(rule \"silk\" (constraint silk_clearance (min 0.1mm)))\n");
    let track = item_id(331);
    let edits = [moves(&track, "-10mm", "0mm"), moves(&track, "10mm", "0mm")];
    let steps = there_and_back("silk flash", &path, &edits);
    all_updated("silk flash", &steps);
    let found = silk_findings(&steps);
    assert!(found[0] == found[1] + 1, "{found:?}");
}

fn codes(steps: &[Step], code: &str) -> Vec<Vec<Vec<u32>>> {
    steps.iter().map(|step| coded(&step.order, code)).collect()
}

#[test]
#[ignore = "release: the pad findings of an edited footprint are computed again while another footprint keeps its own, also after a footprint is deleted"]
fn footprint_pad_findings_follow_the_footprint_that_changes() {
    let pad = |n: u32, margin: &str| format!("(pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\") {margin} (uuid \"{}\"))", item_id(n));
    let items = format!("{OUTLINE}{}{}{}", edge_pad_footprint(401, (100.0, 100.0), &pad(403, "(solder_mask_margin -2)")), edge_pad_footprint(411, (120.0, 100.0), &pad(413, "(solder_mask_margin -2)")), plain_track(421, (100.0, 120.0), (110.0, 120.0), 1));
    let path = synthetic_on("footprint-pads", &silk_head(), &items);
    let edits = [deletes(&item_id(401)), moves(&item_id(421), "0mm", "1mm"), sets(&item_id(411), "Reference", json!("J9")), moves(&item_id(411), "1mm", "0mm")];
    let steps = there_and_back("footprint pads", &path, &edits);
    all_updated("footprint pads", &steps);
    let found = codes(&steps, "Padstack");
    assert_eq!(found[0].len(), 1, "{found:?}");
    assert_eq!(found[1], found[3], "{found:?}");
}

#[test]
#[ignore = "release: the library findings of a footprint follow its own edit, its delete and its undo"]
fn library_findings_follow_the_footprint_that_changes() {
    let items = format!("{OUTLINE}{}{}{}", sized_text_footprint(431, (100.0, 100.0)), sized_text_footprint(441, (120.0, 100.0)), sized_text_footprint(451, (140.0, 100.0))).replace("(footprint \"X\"", "(footprint \"Nowhere:X\"");
    let path = synthetic_on("footprint-library", &silk_head(), &items);
    let edits = [deletes(&item_id(441)), moves(&item_id(431), "0mm", "1mm"), moves(&item_id(451), "1mm", "0mm")];
    let steps = there_and_back("footprint library", &path, &edits);
    let found = codes(&steps, "LibFootprintIssues");
    assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2], "{found:?}");
}

#[test]
#[ignore = "release: a footprint that stops matching its library copy gains a mismatch finding while another footprint keeps its result"]
fn library_mismatch_findings_follow_the_footprint_that_changes() {
    let pad = |n: u32| format!("(pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\") (uuid \"{}\"))", item_id(n));
    let footprint = |n: u32, x: f64| edge_pad_footprint(n, (x, 100.0), &pad(n + 2)).replace("(footprint \"X\"", "(footprint \"Local:X\"");
    let items = format!("{OUTLINE}{}{}", footprint(461, 100.0), footprint(471, 120.0));
    let path = synthetic_on("footprint-mismatch", &silk_head(), &items);
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir.join("local.pretty")).unwrap();
    std::fs::write(dir.join("fp-lib-table"), "(fp_lib_table (version 7) (lib (name \"Local\") (type \"KiCad\") (uri \"${KIPRJMOD}/local.pretty\") (options \"\") (descr \"\")))").unwrap();
    std::fs::write(dir.join("local.pretty/X.kicad_mod"), "(footprint \"X\" (version 20241229) (generator \"pcbnew\") (layer \"F.Cu\") (property \"Reference\" \"REF**\" (at 0 -3 0) (layer \"F.SilkS\") (effects (font (size 1 1) (thickness 0.15)))) (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\")))").unwrap();
    let width = |n: u32, nm: i64| sets(&item_id(n), "Size X", json!(nm));
    let edits = [width(463, 2_000_000), width(473, 2_000_000), width(463, 1_000_000)];
    let steps = there_and_back("footprint mismatch", &path, &edits);
    all_updated("footprint mismatch", &steps);
    assert_eq!(codes(&steps, "LibFootprintMismatch"), [vec![vec![461]], vec![vec![461], vec![471]], vec![vec![471]]]);
}

#[test]
#[ignore = "release: without a refill, the track named in a missing connection on one net does not depend on the tracks of another net that were there at the last check"]
fn pins_a_bug_the_order_of_tied_clusters_follows_edits_of_another_net() {
    let segment = |n: u32, from: (f64, f64), to: (f64, f64), layer: &str, net: u32| plain_track(n, from, to, net).replace("F.Cu", layer);
    let items: String = (0..40)
        .map(|n| {
            let x = 95.0 + 2.0 * f64::from(n);
            let filler = segment(600 + n, (x, 120.0), (x, 125.0), "F.Cu", 2);
            if n % 4 != 0 {
                return filler;
            }
            format!("{filler}{}{}", segment(500 + n, (x, 95.0), (x, 100.0), "F.Cu", 1), segment(540 + n, (x, 100.0), (x, 105.0), "B.Cu", 1))
        })
        .collect();
    let path = synthetic("tied-clusters", &format!("{OUTLINE}{items}"));
    let edits: Vec<Value> = (0..40).filter(|n| n % 4 != 0).map(|n| deletes(&item_id(600 + n))).collect();
    let steps = agree_with("tied clusters", &path, &edits, Wanted { refill: false, ..wanted() });
    all_updated("tied clusters", &steps);
    assert!(steps.iter().all(|step| step.markers > 0), "the tied clusters stay unconnected");
}
