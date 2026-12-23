use kelvin_engine::ax::{Doc, merged, needs, operation_guide};
use kelvin_engine::core::Engine;
use serde_json::{Value, json};

use super::tests::{copied, scratch};
use super::{Syntax, Views, call, in_scope};

#[test]
fn a_create_path_without_a_project_name_is_refused_before_any_file_is_written() {
    let dir = scratch("ax-create-unnamed");
    let root = dir.to_str().unwrap();
    let inside = [format!("{root}/."), format!("{root}/.."), format!("{root}/sub/."), format!("{root}/.kicad_pro"), format!("{root}/..kicad_pro"), format!("{root}/  ")];
    for path in inside.iter().map(String::as_str).chain(["", ".", "..", "/", ".kicad_pro"]) {
        let Err(refused) = super::create_project(json!({ "path": path }), Syntax::Mcp) else { panic!("{path:?} made a project") };
        assert!(refused.contains("names no project"), "{path:?}: {refused}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{path:?} wrote into the folder");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn create_reports_the_folder_that_holds_each_new_file() {
    let dir = scratch("ax-create-folder");
    let root = dir.to_str().unwrap().replace('\\', "/");
    for (chosen, stem) in [("node", "node/node"), ("flat.kicad_pro", "flat")] {
        let (_, reply) = super::create_project(json!({ "path": format!("{root}/{chosen}"), "format": "json" }), Syntax::Mcp).unwrap();
        let summary: Value = serde_json::from_str(&reply.text).unwrap();
        let want = ["kicad_pro", "kicad_sch", "kicad_pcb"].map(|extension| format!("{root}/{stem}.{extension}"));
        assert_eq!(summary["created"], json!(want), "{chosen}");
        assert!(want.iter().all(|file| std::path::Path::new(file).is_file()), "{want:?}");
    }
    let Err(refused) = super::create_project(json!({ "path": format!("{root}/node") }), Syntax::Mcp) else { panic!("a second create succeeded") };
    assert!(refused.contains("node/node.kicad_pro") && refused.contains("already exists"), "{refused}");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn looked_up(name: &str) -> Value {
    let reply = call(None, &mut Views::default(), &crate::codemode::docs(), "search", json!({ "query": name, "format": "json" }), Syntax::Mcp).unwrap();
    let mut found: Value = serde_json::from_str(&reply.text).unwrap();
    assert_eq!(found["results"].as_array().map(Vec::len), Some(1), "{found}");
    found["results"][0].take()
}

#[test]
fn the_read_and_edit_example_of_footprint_fields_changes_the_value_when_a_script_runs_it() {
    let code = looked_up("board.edit_footprint_fields")["read"].as_str().unwrap().to_owned();
    let mut engine = Engine::open(&copied("pic_programmer", "field-example", |board| board)).unwrap();
    let value = |engine: &Engine| {
        let board = &engine.design().board.as_ref().unwrap().1;
        let footprint = board.footprints.iter().find(|footprint| footprint.reference() == "R1").unwrap();
        footprint.fields[1].text.base.text.clone()
    };
    assert_ne!(value(&engine), "22k");
    crate::codemode::execute(&mut Default::default(), Some(&mut engine), json!({ "code": code }), kelvin_plugins::Level::All).unwrap();
    assert_eq!(value(&engine), "22k");
}

fn replied(docs: &[Doc], query: &str, limit: usize) -> Value {
    let reply = call(None, &mut Views::default(), docs, "search", json!({ "query": query, "limit": limit, "format": "json" }), Syntax::Mcp).unwrap_or_else(|error| panic!("{query}: {error}"));
    serde_json::from_str(&reply.text).unwrap()
}

fn replied_in_prose(docs: &[Doc], query: &str, limit: usize) -> Value {
    let reply = call(None, &mut Views::default(), docs, "search", json!({ "query": query, "limit": limit, "prose": true, "format": "json" }), Syntax::Mcp).unwrap_or_else(|error| panic!("{query}: {error}"));
    serde_json::from_str(&reply.text).unwrap()
}

fn looked_up_in_prose(name: &str) -> Value {
    let found = replied_in_prose(&crate::codemode::docs(), name, 5);
    assert_eq!(found["results"].as_array().map(Vec::len), Some(1), "{found}");
    found["results"][0].clone()
}

fn ranked_names(reply: &Value) -> Vec<String> {
    let name = |row: &Value| row["name"].as_str().map_or_else(|| row.as_str().unwrap().split('(').next().unwrap().split(" [").next().unwrap().to_owned(), str::to_owned);
    reply["results"].as_array().unwrap().iter().map(name).collect()
}

#[test]
fn a_described_task_finds_an_acceptable_operation_and_a_read_is_never_answered_with_a_write() {
    let docs = crate::codemode::docs();
    let mut families = std::collections::BTreeMap::new();
    let (mut first, mut third, mut wrong, mut missed) = (0, 0, Vec::new(), Vec::new());
    for line in include_str!("../../../engine/src/ax/search_needs_dev.tsv").lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        let [family, need, effect, accept, forbid, _] = cols[..] else { panic!("row: {line:?}") };
        *families.entry(family).or_insert(0) += 1;
        let reply = replied(&docs, need, 3);
        let top = ranked_names(&reply);
        let accepted = |name: &String| accept.split(' ').any(|want| want == name);
        first += usize::from(top.first().is_some_and(&accepted));
        third += usize::from(top.iter().any(&accepted));
        if !top.first().is_some_and(&accepted) {
            missed.push(format!("{need} -> {top:?}"));
        }
        if top.first().is_some_and(|name| forbid.split(' ').any(|no| no == name)) {
            wrong.push(format!("{need}: first is {}", top[0]));
        }
        if effect == "read" && format!("{} {}", reply["needs"], reply["recipe"]).contains("kelvin.apply") {
            wrong.push(format!("{need}: a read got a write: {reply}"));
        }
    }
    assert_eq!(families.values().copied().collect::<Vec<_>>(), [10; 6], "{families:?}");
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(first >= 54 && third >= 58, "top-1 {first}/60, top-3 {third}/60; misses: {missed:#?}");
}

#[test]
fn each_clause_of_a_compound_request_gets_its_own_answer_limit_or_no_match() {
    let docs = crate::codemode::docs();
    let pool: Vec<&Doc> = docs.iter().collect();
    let mut wrong = Vec::new();
    let mut rows = 0;
    for line in include_str!("../../../engine/src/ax/search_needs_compound.tsv").lines() {
        rows += 1;
        let (query, groups) = line.split_once('\t').unwrap();
        let asked = needs(&pool, query, in_scope);
        let groups: Vec<&str> = groups.split(" / ").collect();
        let fits = asked.len() == groups.len()
            && asked.iter().zip(&groups).all(|(need, group)| match *group {
                "-" => need.limit && need.hits.is_empty(),
                "?" => !need.limit && need.hits.is_empty(),
                group => need.hits.first().is_some_and(|best| group.split(' ').any(|want| want == best.name)),
            });
        if !fits {
            let got: Vec<_> = asked.iter().map(|need| (&need.text, need.limit, need.hits.first().map(|doc| &doc.name))).collect();
            wrong.push(format!("{query}: {got:?}"));
        }
    }
    assert_eq!(rows, 20);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_nonsense_request_matches_nothing_and_an_ambiguous_or_misspelt_one_says_so() {
    let docs = crate::codemode::docs();
    let pool: Vec<&Doc> = docs.iter().collect();
    let mut rows = 0;
    for line in include_str!("../../../engine/src/ax/search_needs_controls.tsv").lines() {
        rows += 1;
        let (query, want) = line.split_once('\t').unwrap();
        let asked = needs(&pool, query, in_scope);
        let got: Vec<_> = merged(&asked).iter().take(4).map(|doc| doc.name.as_str()).collect();
        if want == "none" {
            assert!(got.is_empty(), "{query}: {got:?}");
        } else if let Some(name) = want.strip_prefix("corrected:") {
            assert_eq!((got.first().copied(), asked[0].read_as.as_deref()), (Some(name), Some(name)), "{query}");
        } else {
            let offered: Vec<&str> = asked[0].choices.iter().map(|(name, _)| *name).collect();
            assert!(want.split(' ').all(|name| offered.contains(&name)), "{query}: offered {offered:?}");
        }
    }
    assert_eq!(rows, 12);
}

#[test]
fn a_shared_best_hit_answers_both_clauses_and_is_listed_once() {
    let docs = crate::codemode::docs();
    let pool: Vec<&Doc> = docs.iter().collect();
    let asked = needs(&pool, "zone.fill; refill the zones", in_scope);
    let best: Vec<_> = asked.iter().map(|need| need.hits.first().map(|doc| doc.name.as_str())).collect();
    assert_eq!(best, [Some("zone.fill"), Some("zone.fill")]);
    assert_eq!(merged(&asked).iter().filter(|doc| doc.name == "zone.fill").count(), 1);
}

#[test]
fn hiding_a_label_leads_with_the_patch_and_showing_it_leads_with_the_read() {
    let docs = crate::codemode::docs();
    let hide = replied(&docs, "hide R1's reference, leave the value", 5);
    let patch = hide["needs"][0].as_str().unwrap();
    for part in ["board.patch_fields [edit]", r#"changes: [{footprint: "pcb:R1", field: "Reference", shown: false}]"#, r#"read: kelvin.query("board.footprint_field_table""#, "preview: true"] {
        assert!(patch.contains(part), "{part:?} is not in {patch:?}");
    }
    assert!(hide["needs"][1].as_str().unwrap().contains("leave the value: a limit"), "{hide}");

    let show = replied(&docs, "show R1's reference", 5);
    assert_eq!(ranked_names(&show)[0], "board.footprint_field_table", "{show}");
    assert!(show["needs"][0].as_str().unwrap().contains(r#"kelvin.query("board.footprint_field_table", {footprint: "R1"})"#), "{show}");
    assert!(!format!("{} {}", show["needs"], show["recipe"]).contains("patch_fields"), "{show}");
}

#[test]
fn lookup_by_reference_returns_one_runnable_read_for_every_requested_part() {
    let docs = crate::codemode::docs();
    let project = copied("ecc83", "find-references", |board| board).with_file_name("ecc83-pp.kicad_pro");
    let mut engine = Engine::open(&project).unwrap();
    let revision = engine.revision();
    for (query, kind, count) in [("Find R1", "part", 1), ("Find pads of R1, R2", "pad", 4), ("Find pins on R1 and R2", "pin", 4)] {
        let reply = replied(&docs, query, 3);
        assert_eq!(ranked_names(&reply)[0], "kelvin.find", "{reply}");
        let (_, code) = reply["needs"][0].as_str().unwrap().split_once(" -> ").unwrap();
        let output = crate::codemode::execute(&mut Default::default(), Some(&mut engine), json!({"code":code,"format":"json"}), kelvin_plugins::Level::Read).unwrap();
        let data: Value = serde_json::from_str(&output.text).unwrap();
        assert_eq!(data["result"]["kind"], kind, "{output:?}");
        assert_eq!(data["result"]["matches"], count, "{output:?}");
        assert_eq!(engine.revision(), revision);
    }
    let library = replied(&docs, "Find the library footprint for R1", 3);
    assert_eq!(ranked_names(&library)[0], "kelvin.lib.find", "{library}");
}

#[test]
fn search_distinguishes_import_export_and_removal_even_for_the_same_object() {
    let docs = crate::codemode::docs();
    for (query, first) in [
        ("import a footprint from a .kicad_mod file", "footprint.import"),
        ("write a footprint to a .kicad_mod file", "footprint.export_file"),
        ("save a footprint to file", "footprint.export_file"),
        ("delete a copper zone", "item.delete"),
        ("remove the fill from a zone", "zone.unfill"),
        ("move a mounting hole", "item.move"),
        ("delete a mounting hole", "item.delete"),
        ("remove 3d models", "board.set_footprint_models"),
    ] {
        let reply = replied(&docs, query, 3);
        assert_eq!(ranked_names(&reply)[0], first, "{query}: {reply}");
        assert_eq!(reply.get("recipe"), None, "{query}: {reply}");
    }
    let out = replied(&docs, "save the netlist to a file", 3);
    assert_eq!(ranked_names(&out)[0], "job.run");
    assert!(out["recipe"].as_str().unwrap().contains("out/design.net"), "{out}");
    let input = replied(&docs, "import a netlist file", 3);
    assert_eq!(ranked_names(&input)[0], "board.import_netlist");
    assert!(input["recipe"].as_str().unwrap().contains("board.import_netlist"), "{input}");
}

#[test]
fn a_forbidden_step_is_never_promoted_to_the_recipe_or_the_first_result() {
    let docs = crate::codemode::docs();
    for (query, action) in [
        ("Check the board, don't export STEP", "kelvin.inspect"),
        ("check design without a STEP export", "kelvin.inspect"),
        ("route board but do not save project files", "board.autoroute"),
        ("rename net, preview only", "net.rename"),
        ("rename net and don't save", "net.rename"),
        ("show changes but don’t compare Git commits", "kelvin.changes"),
    ] {
        let reply = replied(&docs, query, 3);
        assert_eq!(ranked_names(&reply)[0], action, "{query}: {reply}");
        assert_eq!(reply.get("recipe"), None, "{query}: {reply}");
        assert!(!reply["needs"].to_string().contains("save:true"), "{query}: {reply}");
    }
    let export = replied(&docs, "export STEP", 3);
    assert_eq!(ranked_names(&export)[0], "job.run");
    assert!(export["recipe"].as_str().unwrap().contains("--board-only"), "{export}");
    let editable = replied(&docs, "rename net", 3);
    assert!(editable["recipe"].as_str().unwrap().contains("kelvin.apply('net.rename'"), "{editable}");
}

#[test]
fn asking_for_opens_instead_of_a_route_yields_a_read_and_no_route_recipe() {
    let docs = crate::codemode::docs();
    for query in ["Find unconnected pad ends instead of routing", "show unrouted pads rather than adding copper"] {
        let reply = replied(&docs, query, 3);
        assert_eq!(ranked_names(&reply)[0], "kelvin.board.opens", "{reply}");
        assert!(reply["needs"][1].as_str().unwrap().ends_with("a limit on the other calls, not a call"), "{reply}");
        assert!(!reply["recipe"].to_string().contains("kelvin.apply"), "{reply}");
    }
}

#[test]
fn every_search_example_runs_and_does_what_its_effect_says() {
    let project = copied("ecc83", "search-examples", |board| board).with_file_name("ecc83-pp.kicad_pro");
    let mut engine = Engine::open(&project).unwrap();
    let run = |engine: &mut Engine, op: &str| {
        let code = operation_guide(op).and_then(|guide| guide.example).unwrap_or_else(|| panic!("{op} has no example"));
        crate::codemode::execute(&mut Default::default(), Some(engine), json!({ "code": code }), kelvin_plugins::Level::All).unwrap_or_else(|error| panic!("{op}: {error}"));
    };
    let r1 = |engine: &Engine| engine.design().pcb().footprints.iter().find(|footprint| footprint.reference() == "R1").unwrap().clone();
    let shown = |engine: &Engine| r1(engine).fields.iter().map(|field| (field.name(), field.text.base.text.clone(), field.text.base.visible)).collect::<Vec<_>>();
    let setup = |engine: &Engine, page: &str| engine.query("setup", &json!({ "page": page })).unwrap();

    let mut wanted = shown(&engine);
    wanted[0].2 = false;
    run(&mut engine, "board.patch_fields");
    assert_eq!(shown(&engine), wanted);

    let revision = engine.revision();
    run(&mut engine, "board.footprint_field_table");
    run(&mut engine, "board.tidy_silkscreen");
    assert_eq!(engine.revision(), revision, "a read and a preview change nothing");

    run(&mut engine, "text_variables.set");
    assert_eq!(setup(&engine, "text_variables")["variables"], json!({ "REVISION": "B" }));
    run(&mut engine, "kelvin.setup");
    assert_eq!(setup(&engine, "title_block")["title"], json!("Node"));

    run(&mut engine, "constraints.set");
    assert_eq!(setup(&engine, "constraints")["min_through_hole_diameter"], json!(300_000));
    run(&mut engine, "net_classes.merge");
    let classes = setup(&engine, "net_classes");
    let power = classes["classes"].as_array().unwrap().iter().find(|class| class["name"] == "Power");
    assert_eq!(power.map(|class| &class["via_drill"]), Some(&json!(400_000)), "{classes}");
    run(&mut engine, "board.set_pad_properties");
    assert_eq!(r1(&engine).pads.iter().map(|pad| pad.padstack.drill.size.x == 900_000).collect::<Vec<_>>(), [true, false]);
    run(&mut engine, "zone.fill");
    run(&mut engine, "board_item.lock");
    assert!(r1(&engine).locked);
    std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
}

#[test]
fn text_variables_are_not_routed_to_graphics_and_show_their_object_shape() {
    let docs = crate::codemode::docs();
    let pool: Vec<&Doc> = docs.iter().collect();
    for query in ["set text variables", "set project text variables; set title block"] {
        let asked = needs(&pool, query, in_scope);
        assert_eq!(asked[0].hits.first().map(|doc| doc.name.as_str()), Some("text_variables.set"), "{query}");
        assert!(asked[0].choices.is_empty(), "{query}: {:?}", asked[0].choices);
    }
    let found = replied(&docs, "set text variables", 3);
    let line = found["results"][0].as_str().unwrap();
    assert!(line.starts_with(r#"text_variables.set(variables: {NAME: "value"}"#), "{line}");
    assert!(found["needs"][0].as_str().unwrap().contains(r#"{variables: {REVISION: "B"}}"#), "{found}");
}

#[test]
fn a_write_across_setup_areas_leads_with_the_combined_call_and_a_read_does_not() {
    let mut docs = crate::codemode::docs();
    for query in ["set project variables and net classes", "edit net classes and layer stack", "set title block and text variables", "change the title block and text variables"] {
        let write = replied(&docs, query, 5);
        assert_eq!(ranked_names(&write)[0], "kelvin.setup", "{write}");
        assert!(write["needs"][0].as_str().unwrap().contains("kelvin.setup({text_variables:"), "{write}");
    }
    for query in ["show title block and text variables", "show title block; edit net classes", "set net classes but leave the title block"] {
        let read = replied(&docs, query, 5);
        assert_ne!(ranked_names(&read)[0], "kelvin.setup", "{query}: {read}");
        assert!(!read["needs"].to_string().contains("kelvin.setup("), "{query}: {read}");
    }
    docs.retain(|doc| doc.name != "kelvin.setup");
    let absent = replied(&docs, "set title block and text variables", 5);
    assert!(!absent.to_string().contains("kelvin.setup"), "{absent}");
}

#[test]
fn a_netlist_simulation_is_told_that_the_simulator_runs_the_open_schematic() {
    let exact = looked_up("kelvin sim netlist");
    assert_eq!(exact["via"], "shell", "{exact}");
    assert!(exact["about"].as_str().unwrap().contains("--signal"), "{exact}");
    for query in ["simulate a spice netlist", "measure a circuit frequency response"] {
        let found = replied(&crate::codemode::docs(), query, 3);
        assert_eq!(ranked_names(&found)[0], "kelvin.sim.run", "{found}");
        let hint = found["needs"][0].as_str().unwrap();
        assert!(hint.contains("takes no netlist file") && hint.contains("kelvin sim netlist FILE"), "{found}");
        if query.contains("netlist") {
            assert!(hint.starts_with(&format!("{query}: run kelvin sim netlist FILE")), "{hint}");
        }
    }
}

#[test]
fn searching_for_a_follow_up_does_not_send_the_agent_back_to_the_original_edit() {
    let docs = crate::codemode::docs();
    for query in ["resume a stopped route", "how to continue routing"] {
        let reply = replied(&docs, query, 3);
        assert_eq!(ranked_names(&reply)[0], "board.autoroute", "{reply}");
        assert!(reply["recipe"].as_str().unwrap().contains("kelvin.apply('board.autoroute', {continue_id:"), "{reply}");
    }
    let reply = replied(&docs, "approve rule changes", 3);
    let approval = reply["recipe"].as_str().unwrap();
    assert!(approval.contains("reviewing every change in rule_diff") && approval.contains("do {save: true, expected_rules:"), "{reply}");
    let read = replied(&docs, "show saved design rules", 3);
    assert!(!read["recipe"].to_string().contains("save: true"), "{read}");
}

#[test]
fn compound_names_keep_the_exact_contract_including_types_across_pages() {
    let docs = crate::codemode::docs();
    let query = "kelvin.footprints(); type:Footprint; constraints.set; kelvin.footprints";
    let mixed = replied(&docs, "kelvin.drc(); erc(); board.no_such_op; kelvin.inspect", 4);
    assert_eq!(ranked_names(&mixed), ["kelvin.drc", "kelvin.erc", "kelvin.inspect"]);
    assert_eq!(mixed["needs"], json!(["board.no_such_op: no exact match"]));
    let short = replied(&docs, "items; properties; propeties; kelvin.drc", 5);
    assert_eq!(ranked_names(&short), ["items", "kelvin.properties", "kelvin.drc"]);
    assert_eq!(short["needs"], json!(["propeties: no exact match"]));
    let nouns = replied(&docs,"tracks; parts", 2);
    assert_eq!(ranked_names(&nouns), ["kelvin.find"]);
    assert_eq!(nouns["needs"],json!([r#"tracks: kelvin.find({kind: "track"})"#, r#"parts: kelvin.find({kind: "part"})"#]));
    let first = replied(&docs, query, 2);
    assert_eq!(first["matches"], 3);
    assert_eq!(ranked_names(&first), ["kelvin.footprints","Footprint"]);
    let args = json!({"query":query, "from":first["next_from"], "format":"json"});
    let last = call(None, &mut Views::default(), &docs, "search", args, Syntax::Do).unwrap();
    let last: Value = serde_json::from_str(&last.text).unwrap();
    assert_eq!(last["results"], json!([looked_up("constraints.set")]));
    assert!(last.get("next_from").is_none());
}

#[test]
fn an_exact_lookup_returns_the_operation_and_its_calling_convention_in_one_result() {
    let docs = crate::codemode::docs();
    let mut failures = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    for doc in &docs {
        *counts.entry(doc.via).or_insert(0) += 1;
        let query = if doc.name.starts_with(char::is_uppercase) { format!("type:{}", doc.name) } else { doc.name.clone() };
        let args = json!({"query":query, "format":"json", "limit":1});
        let reply = call(None, &mut Views::default(), &docs, "search", args, Syntax::Do);
        let value: Value = reply.map(|r| serde_json::from_str(&r.text).unwrap()).unwrap_or_default();
        let first = &value["results"][0];
        let names = first["args"].as_array().into_iter().flatten().filter_map(|arg| arg.as_str()?.split_once(':').map(|(name, _)| name.trim_end_matches('?')));
        if first["name"] != doc.name || first["via"] != doc.via || value["results"].as_array().map(Vec::len) != Some(1)
            || !names.eq(doc.args.iter().map(|arg| arg.name.as_str())) {
            failures.push(format!("{query} ({}) -> {}", doc.via, first["name"]));
        }
    }
    assert!(failures.is_empty(), "{} misses: {failures:?}. Lookup coverage: {counts:?}", failures.len());
}

#[test]
fn a_guide_lookup_reads_only_the_requested_workflow_without_an_open_design() {
    let mut views = Views::default();
    for (name, needs, excludes) in [
        ("guide:settings", "replace: true", "## New design"),
        ("guide:setup track width", "replace: true", "## New design"),
        ("kelvin-design.md", "kelvin.build(", "## Project setup"),
    ] {
        let reply = call(None, &mut views, &[], "search", json!({"query":name, "format":"json"}), Syntax::Do).unwrap();
        let content: Value = serde_json::from_str(&reply.text).unwrap();
        let page = content["guide"].as_str().unwrap_or_default();
        assert!(page.contains(needs) && !page.contains(excludes), "wrong workflow for {name}");
    }
    let refusal = call(None, &mut views, &[], "search", json!({"query":"guide:../other"}), Syntax::Do).err().unwrap();
    assert!(refusal.contains("settings") && refusal.contains("design"), "{refusal}");
}

fn reply_bytes(reply: &Value) -> usize {
    serde_json::to_vec(&reply["results"]).unwrap().len()
}

#[test]
fn a_batch_of_exact_names_lists_every_contract_in_one_bounded_reply_even_when_one_is_huge() {
    let docs = crate::codemode::docs();
    let names = ["board_item.set_track_via_properties", "board.autoplace_selected", "board.update_from_schematic"];
    let reply = replied_in_prose(&docs, &format!("{}; board.no_such_op", names.join("; ")), 5);
    assert_eq!(ranked_names(&reply), names, "{reply}");
    assert!(reply.get("next_from").is_none(), "{reply}");
    assert_eq!(reply["needs"], json!(["board.no_such_op: no exact match"]));
    assert!(reply_bytes(&reply) <= kelvin_plugins::REPLY_RESULT_BYTES, "{} bytes", reply_bytes(&reply));
    assert!(reply["showing"].as_str().unwrap().contains("search one name alone for its full contract"), "{reply}");
    let huge = &reply["results"][0];
    assert!(huge["args"].as_array().is_some_and(|args| !args.is_empty()), "{huge}");
    assert_ne!(*huge, looked_up_in_prose(names[0]));
    for (shown, name) in reply["results"].as_array().unwrap().iter().zip(names).skip(1) {
        assert_eq!(*shown, looked_up_in_prose(name), "a contract that fits is not shortened: {name}");
    }
}

#[test]
fn a_shortened_contract_keeps_its_call_line_return_and_effect() {
    let docs = crate::codemode::docs();
    let mut biggest: Vec<(usize, String)> = docs
        .iter()
        .filter(|doc| operation_guide(&doc.name).is_some_and(|guide| guide.call.is_some() || guide.returns.is_some() || guide.effect.is_some()))
        .map(|doc| (serde_json::to_vec(&super::exact_entry(doc)).unwrap().len(), doc.name.clone()))
        .collect();
    biggest.sort_unstable_by(|a, b| b.cmp(a));
    let names: Vec<String> = biggest.into_iter().take(5).map(|(_, name)| name).collect();
    let reply = replied_in_prose(&docs, &names.join("; "), 5);
    assert_eq!(ranked_names(&reply), names, "{reply}");
    assert!(reply_bytes(&reply) <= kelvin_plugins::REPLY_RESULT_BYTES, "{} bytes", reply_bytes(&reply));
    for shown in reply["results"].as_array().unwrap() {
        let guide = operation_guide(shown["name"].as_str().unwrap()).unwrap();
        assert_eq!(shown["call"], json!(guide.call), "{shown}");
        if shown["name"] == "setup" {
            assert_eq!(shown["returns"], "without page {pages:string[]}, with page the requested settings. Search setup alone for each page's fields.");
            assert_eq!(looked_up_in_prose("setup")["returns"], json!(guide.returns));
        } else {
            assert_eq!(shown["returns"], json!(guide.returns), "{shown}");
        }
        assert_eq!(shown["effect"], json!(guide.effect), "{shown}");
        assert!(shown["args"].as_array().is_some_and(|args| !args.is_empty()), "{shown}");
    }
}

#[test]
fn a_wide_command_lookup_lists_each_argument_without_the_dialog_prose_unless_asked() {
    let docs = crate::codemode::docs();
    let name = "board_item.set_track_via_properties";
    let doc = docs.iter().find(|doc| doc.name == name).unwrap();
    let (short, full) = (looked_up(name), looked_up_in_prose(name));
    let size = |entry: &Value| entry.to_string().len();
    assert!(size(&short) * 3 < size(&full), "{} B against {} B", size(&short), size(&full));
    let listed = short["args"].as_array().unwrap().iter().filter_map(Value::as_str).map(|row| row.split_once(':').unwrap().0.trim_end_matches('?'));
    assert!(listed.eq(doc.args.iter().map(|arg| arg.name.as_str())), "{short}");
    assert!(short["call"].as_str().is_some_and(|call| call.contains(name)), "{short}");
    assert!(!short.to_string().contains("Omit to leave unchanged") && full.to_string().contains("Omit to leave unchanged"));
}

#[test]
fn paging_a_batch_of_exact_names_reaches_each_name_once_in_order() {
    let docs = crate::codemode::docs();
    let names: Vec<String> = docs.iter().filter(|doc| doc.args.len() > 12 && !doc.name.starts_with(char::is_uppercase)).take(9).map(|doc| doc.name.clone()).collect();
    assert!(names.len() >= 6, "{names:?}");
    let query = names.join("; ");
    let (mut seen, mut from, mut pages) = (Vec::new(), None, 0);
    loop {
        let mut args = json!({ "query": query, "limit": 4, "format": "json" });
        if let Some(from) = from {
            args["from"] = json!(from);
        }
        let page = call(None, &mut Views::default(), &docs, "search", args, Syntax::Mcp).unwrap();
        let page: Value = serde_json::from_str(&page.text).unwrap();
        assert_eq!(page["matches"], names.len(), "{page}");
        assert!(reply_bytes(&page) <= kelvin_plugins::REPLY_RESULT_BYTES);
        seen.extend(ranked_names(&page));
        pages += 1;
        from = page.get("next_from").and_then(Value::as_u64);
        if from.is_none() || pages > 9 {
            break;
        }
    }
    assert_eq!(seen, names);
    assert!(pages >= 2, "{pages} pages");
}

#[test]
fn a_named_contract_beside_an_unknown_name_is_still_given_in_full() {
    let docs = crate::codemode::docs();
    let reply = replied(&docs, "board.autoroute; board.no_such_op", 5);
    assert_eq!(reply["results"], json!([looked_up("board.autoroute")]));
    assert!(reply.get("showing").is_none(), "{reply}");
    assert_eq!(reply["needs"], json!(["board.no_such_op: no exact match"]));
}

#[test]
fn selecting_items_and_checking_limits_lead_to_queries_even_when_the_question_names_an_edit() {
    let docs = crate::codemode::docs();
    for (request, target) in [
        ("Draw a loop around these pads to select them", "board.select_lasso"),
        ("Pick all objects inside an irregular polygon", "board.select_lasso"),
        ("Will this pad move violate design rules?", "drc.report"),
        ("How wide should a PCB trace be to carry 3.5A?", "calc.track_width"),
        ("Why did the autorouter fail to connect these nets?", "board.autoroute_failed"),
        ("Delete a pad", "item.delete"),
        ("Draw a polygon on the PCB", "board.add_polygon"),
        ("Pick pads in a rectangle", "board.select_box"),
    ] {
        let reply = replied(&docs, request, 3);
        let names = ranked_names(&reply);
        assert_eq!(names.first().map(String::as_str), Some(target), "{request}: {names:?}");
    }
}
