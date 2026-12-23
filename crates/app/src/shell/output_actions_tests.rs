use std::path::{Path, PathBuf};

use rune::TextEdit;

use super::keymap::{Action, Scope};
use super::palette::form;
use super::plot_board_tests::board_copy;
use super::State;

fn row_of(s: &State, action: Action) -> (&'static str, Scope) {
    let binding = s.keymap.binding(action);
    (binding.id, binding.scope)
}

fn point_at(s: &mut State, file: &Path) {
    s.palette.form.as_mut().expect("the dialog is open").export.as_mut().expect("it is an export dialog").path = TextEdit::new(file.to_string_lossy().as_ref());
    form::check(s);
}

fn write(s: &mut State, file: &Path) {
    point_at(s, file);
    form::apply(s);
}

fn out(directory: &Path, name: &str) -> PathBuf {
    directory.join("out").join(name)
}


#[test]
fn pcbnew_editorcontrol_generateipc2581file_and_generateodbppfile_write_one_file_each() {
    let (directory, mut s) = board_copy("act-ipc");
    assert_eq!(row_of(&s, Action::ExportIpc2581), ("pcbnew.EditorControl.generateIPC2581File", Scope::Board));
    assert_eq!(row_of(&s, Action::ExportOdb), ("pcbnew.EditorControl.generateODBPPFile", Scope::Board));
    let ipc = out(&directory, "board.xml");
    s.run(Action::ExportIpc2581);
    write(&mut s, &ipc);
    assert!(std::fs::read_to_string(&ipc).is_ok_and(|text| text.contains("IPC-2581")), "the IPC-2581 file is written");
    s.run(Action::ExportIpc2581);
    let path = |s: &State| s.palette.form.as_ref().unwrap().export.as_ref().unwrap().path.text.clone();
    assert!(path(&s).ends_with("pic_programmer.xml"), "{}", path(&s));
    s.palette.form.as_mut().unwrap().toggle("compress", true);
    form::check(&mut s);
    assert!(path(&s).ends_with("pic_programmer.zip"), "Compress output switches the file to .zip: {}", path(&s));
    s.palette.form.as_mut().unwrap().toggle("compress", false);
    form::check(&mut s);
    assert!(path(&s).ends_with("pic_programmer.xml"), "{}", path(&s));
    s.palette.form = None;
    let odb = out(&directory, "board-odb.zip");
    s.run(Action::ExportOdb);
    write(&mut s, &odb);
    assert!(std::fs::metadata(&odb).is_ok_and(|meta| meta.len() > 0), "the ODB++ archive is written");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[ignore = "release: rescue E; D-356 output is covered by netlist/export gates."]
fn pcbnew_editorcontrol_generated356file_writes_the_netlist_and_the_option_drops_the_unconnected_pads() {
    let (directory, mut s) = board_copy("act-d356");
    assert_eq!(row_of(&s, Action::GenerateD356), ("pcbnew.EditorControl.generateD356File", Scope::Board));
    let all = out(&directory, "all.d356");
    s.run(Action::GenerateD356);
    write(&mut s, &all);
    let text = std::fs::read_to_string(&all).expect("the netlist file is written");
    assert!(text.lines().any(|line| line.starts_with("317") || line.starts_with("327")), "the file holds test point records: {}", &text[..text.len().min(200)]);
    let connected = out(&directory, "connected.d356");
    s.run(Action::GenerateD356);
    s.palette.form.as_mut().unwrap().toggle("do_not_export_unconnected_pads", true);
    write(&mut s, &connected);
    let kept = std::fs::read_to_string(&connected).expect("the second file is written");
    assert!(kept.lines().count() <= text.lines().count() && !kept.contains("N/C"), "no unconnected pad stays");
    let _ = std::fs::remove_dir_all(&directory);
}


#[test]
fn the_gencad_dialog_asks_before_it_replaces_a_file_and_replaces_it_on_the_second_press() {
    let (directory, mut s) = board_copy("act-gencad-replace");
    let file = out(&directory, "again.cad");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "KEEP").unwrap();
    s.run(Action::ExportGencad);
    write(&mut s, &file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "KEEP", "the first press does not write");
    let message = match &s.palette.form.as_ref().unwrap().outcome {
        form::Outcome::Failed(message) => message.clone(),
        _ => String::new(),
    };
    assert!(message.contains("already exists"), "{message}");
    form::apply(&mut s);
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("$HEADER"), "the second press replaces the file");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[ignore = "release: rescue E; Footprint report writer is covered by export gates."]
fn pcbnew_editorcontrol_generatereportfile_writes_the_footprint_report_in_the_chosen_folder() {
    let (directory, mut s) = board_copy("act-report");
    assert_eq!(row_of(&s, Action::GenerateReport), ("pcbnew.EditorControl.generateReportFile", Scope::Board));
    s.run(Action::GenerateReport);
    let folder = directory.join("out");
    point_at(&mut s, &folder);
    form::apply(&mut s);
    let report = std::fs::read_to_string(folder.join("pic_programmer.rpt")).expect("the report is written next to the name of the board");
    assert!(report.starts_with("## Footprint report - date") && report.contains("$BeginDESCRIPTION") && report.contains("$EndDESCRIPTION"), "{}", &report[..report.len().min(120)]);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[ignore = "release: rescue E; CMP writer is covered by export gates."]
fn pcbnew_editorcontrol_exportfootprintassociations_writes_the_cmp_file() {
    let (directory, mut s) = board_copy("act-cmp");
    assert_eq!(row_of(&s, Action::ExportCmp), ("pcbnew.EditorControl.exportFootprintAssociations", Scope::Board));
    let cmp = out(&directory, "board.cmp");
    s.run(Action::ExportCmp);
    write(&mut s, &cmp);
    let text = std::fs::read_to_string(&cmp).expect("the association file is written");
    assert!(text.starts_with("Cmp-Mod V01 Created by PcbNew") && text.contains("BeginCmp") && text.trim_end().ends_with("EndListe"));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[ignore = "release: rescue E; PCB BOM writer is covered by export gates."]
fn pcbnew_editorcontrol_generatebom_writes_one_line_for_each_value_and_footprint() {
    let (directory, mut s) = board_copy("act-pcbbom");
    assert_eq!(row_of(&s, Action::GeneratePcbBom), ("pcbnew.EditorControl.generateBOM", Scope::Board));
    let bom = out(&directory, "board.csv");
    s.run(Action::GeneratePcbBom);
    write(&mut s, &bom);
    let text = std::fs::read_to_string(&bom).expect("the bill of materials is written");
    assert!(text.starts_with("\"Id\";\"Designator\";\"Footprint\";\"Quantity\";\"Designation\";\"Supplier and ref\";"));
    assert!(text.lines().count() > 2, "the footprints of the board are listed");
    let _ = std::fs::remove_dir_all(&directory);
}


#[test]
fn the_bom_fields_of_the_ipc2581_form_list_the_field_names_of_the_board_and_guess_as_kicad_does() {
    use kelvin_engine::core::Call;
    use serde_json::{Value, json};
    let (directory, mut s) = board_copy("ipc-fields");
    let id = s.engine.as_ref().unwrap().design().board.as_ref().map(|(_, board)| board.footprints[0].uuid.to_string()).unwrap();
    let mut rows = s.engine.as_ref().unwrap().query("board.footprint_field_table", &json!({ "footprint": id })).unwrap()["fields"].as_array().unwrap().clone();
    for (name, text) in [("Manufacturer", "Acme"), ("DigiKey PN", "296-1234-ND")] {
        rows.push(json!({ "name": name, "text": text, "shown": false, "width": 1_000_000, "height": 1_000_000, "thickness": 150_000, "italic": false, "layer": "F.Fab", "orientation": 0.0, "upright": false, "x": 0, "y": 0, "knockout": false, "mirrored": false }));
    }
    s.engine_call(Call { command: "board.edit_footprint_fields".into(), args: json!({ "footprint": id, "rows": rows }) });
    s.run(Action::ExportIpc2581);
    let choices = |s: &State, name: &str| -> Vec<String> { s.palette.form.as_ref().unwrap().fields.iter().find(|field| field.def.name == name).unwrap().choices().iter().filter_map(Value::as_str).map(str::to_owned).collect() };
    let listed = choices(&s, "field_bom_map.mfg_pn");
    assert_eq!(listed[0], "<none>", "the first choice is none");
    assert!(listed.windows(2).skip(1).all(|pair| pair[0] < pair[1]), "the names are sorted without duplicates: {listed:?}");
    assert!(["Reference", "Value", "Manufacturer", "DigiKey PN"].iter().all(|name| listed.iter().any(|held| held == name)), "{listed:?}");
    let value = |s: &State, name: &str| s.palette.form.as_ref().unwrap().values().get(name).cloned().unwrap_or(Value::Null);
    assert_eq!(value(&s, "field_bom_map.dist"), json!("N/A"), "no distributor part number: N/A");
    let shown = |s: &State, name: &str| {
        let form = s.palette.form.as_ref().unwrap();
        (form.export.as_ref().unwrap().spec.shown)(&Value::Object(form.values()), name)
    };
    assert!(!shown(&s, "field_bom_map.mfg") && !shown(&s, "field_bom_map.dist"), "without part number fields the manufacturer and distributor controls are off");

    s.palette.form.as_mut().unwrap().choose("field_bom_map.mfg_pn", "Value");
    form::changed(&mut s, "field_bom_map.mfg_pn");
    assert!(shown(&s, "field_bom_map.mfg") && !shown(&s, "field_bom_map.dist"));
    assert_eq!(value(&s, "field_bom_map.mfg"), json!("Manufacturer"), "the manufacturer is guessed from the field names");
    s.palette.form.as_mut().unwrap().choose("field_bom_map.dist_pn", "DigiKey PN");
    form::changed(&mut s, "field_bom_map.dist_pn");
    assert_eq!(value(&s, "field_bom_map.dist"), json!("Digi-Key"), "the distributor is guessed from the part number field");
    s.palette.form.as_mut().unwrap().choose("field_bom_map.dist_pn", "<none>");
    form::changed(&mut s, "field_bom_map.dist_pn");
    assert_eq!(value(&s, "field_bom_map.dist"), json!("N/A"));

    let file = out(&directory, "fields.xml");
    write(&mut s, &file);
    let text = std::fs::read_to_string(&file).expect("the file is written with the chosen fields");
    assert!(text.contains("IPC-2581") && text.contains("name=\"Manufacturer\""), "the chosen manufacturer field reaches the file");

    s.run(Action::ExportIpc2581);
    assert_eq!(value(&s, "field_bom_map.mfg_pn"), json!("Value"), "the project file keeps the columns of the last export");
    assert_eq!(value(&s, "field_bom_map.mfg"), json!("Manufacturer"));
    assert_eq!(value(&s, "field_bom_map.dist"), json!("N/A"));
    let _ = std::fs::remove_dir_all(&directory);
}
