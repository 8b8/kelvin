use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Event, State};
use crate::shell::attach::level::allow_every_level;
use crate::shell::open;

#[path = "../../../../cli/tests/common/watch.rs"]
mod watch;

use watch::{WORKER_IS_GONE_WITHIN, WorkerWatch};

const ENDLESS: &str = ".tran 10m 1000 0 1n";

fn opened(test: &str, fixture: &str) -> (State, Sender<Event>, PathBuf) {
    let dir = crate::test_ref::scratch(&format!("attach-simulation-{test}"));
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/tests/fixtures").join(fixture);
    for file in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
    }
    let mut s = State::blank();
    s.install(open::open(&dir.join(format!("{fixture}.kicad_sch")), s.look(), None).unwrap());
    allow_every_level(&mut s);
    let (send, events) = channel();
    s.agents.events = Some(events);
    send.send(Event::Connected { session: 1, name: "Probe".into(), run: None, level: None }).unwrap();
    s.agent_events();
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.first_frame = true;
    (s, send, dir)
}

fn frame(s: &mut State) {
    let started = Instant::now();
    s.agent_events();
    if s.engine_running() {
        s.hand_shown_board_over();
    } else {
        s.take_engine_back();
        s.plugins_poll();
    }
    assert!(started.elapsed() < Duration::from_millis(500), "a frame waited {:?}", started.elapsed());
}

fn call(s: &mut State, send: &Sender<Event>, tool: &str, args: Value) -> Receiver<Result<Value, String>> {
    let (reply, answer) = channel();
    send.send(Event::Call { session: 1, tool: tool.into(), args, reply }).unwrap();
    let started = Instant::now();
    s.agent_events();
    assert!(started.elapsed() < Duration::from_secs(1), "the call holds the window: {:?}", started.elapsed());
    answer
}

fn settle(s: &mut State, answer: &Receiver<Result<Value, String>>, most: Duration) -> Result<String, String> {
    let started = Instant::now();
    loop {
        frame(s);
        match answer.try_recv() {
            Ok(result) => return result.map(|value| value["text"].as_str().map_or_else(|| value.to_string(), str::to_owned)),
            Err(_) => assert!(started.elapsed() < most, "no answer in {most:?}: script {}, away {}, proposal {}, running {}", s.native.running(), s.away.is_some(), s.agents.pending.is_some(), s.agents.running.is_some()),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn divided(said: &str) -> bool {
    let plain: String = said.chars().filter(|c| !c.is_whitespace()).collect();
    ["3", "3.0"].iter().any(|value| plain.contains(&format!("\"value\":{value}}}")) || plain.contains(&format!("\"value\":{value},")))
}

#[test]
fn a_cancel_that_comes_after_the_answer_does_not_stop_the_next_call() {
    let (mut s, send, _) = opened("late-cancel", "sim-divider");
    let check = json!({ "calls": [{ "command": "item.delete", "args": { "ids": [] } }] });
    let first = call(&mut s, &send, "preview_batch", check.clone());
    drop(first.recv_timeout(LONGEST_START).unwrap());
    while !s.agents.running.as_ref().unwrap().is_finished() {
        std::thread::sleep(Duration::from_millis(1));
    }
    s.agents.stop_running(1);
    let next = call(&mut s, &send, "preview_batch", check);
    assert_ne!(settle(&mut s, &next, LONGEST_START), Err("cancelled by the client".into()));
}

const LONGEST_START: Duration = Duration::from_secs(150);

static ONE_WORKER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn contract_an_attached_agent_names_no_simulator_and_opens_no_other_simulation_route() {
    let (mut s, send, dir) = opened("refused", "sim-divider");
    let library = dir.join("marker.dll");
    std::fs::write(&library, "not a library").unwrap();
    let library = library.display().to_string();
    for (tool, args) in [
        ("query", json!({ "name": "sim.run", "args": { "ngspice": library, "command": ".op" } })),
        ("sim_run", json!({ "ngspice": library, "command": ".op" })),
        ("execute", json!({ "code": format!("return kelvin.sim.run({{command: '.op', ngspice: {library:?}}})") })),
    ] {
        let answer = call(&mut s, &send, tool, args);
        let said = settle(&mut s, &answer, LONGEST_START).unwrap_err();
        assert!(said.contains("only the simulator that Kelvin found"), "{tool}: {said}");
    }
    let simulator = kelvin_engine::core::QUERIES.iter().filter(|def| def.effects.contains(&kelvin_engine::core::Effect::RunsSimulator)).map(|def| def.name);
    let (apart, closed): (Vec<_>, Vec<_>) = simulator.partition(|name| ["sim.run", "sim.signals", "sim.trace"].contains(name));
    assert_eq!((apart.len(), closed.len()), (3, 9), "{closed:?}");
    for name in closed {
        for (tool, args) in [("query".to_owned(), json!({ "name": name, "args": { "run": true } })), (name.replace('.', "_"), json!({ "run": true }))] {
            let answer = call(&mut s, &send, &tool, args);
            let said = settle(&mut s, &answer, LONGEST_START).unwrap_err();
            assert!(said.contains("the simulator runs commands and loads libraries"), "{name} by {tool}: {said}");
        }
        let answer = call(&mut s, &send, "execute", json!({ "code": format!("return kelvin.query({name:?}, {{}})") }));
        let said = settle(&mut s, &answer, LONGEST_START).unwrap_err();
        assert!(said.contains("not allowed in a script"), "{name}: {said}");
    }
}

#[test]
#[ignore = "release: needs the built kelvin program and the ngspice shared library"]
fn contract_an_attached_agent_simulates_the_open_schematic_and_starts_no_program() {
    let _alone = ONE_WORKER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut s, send, dir) = opened("numbers", "sim-divider");
    let made = |name: &str| dir.join(name).display().to_string().replace('\\', "/");
    for (tool, args) in [
        ("query", json!({ "name": "sim.run", "args": { "command": ".op" }, "format": "json" })),
        ("sim_run", json!({ "command": ".op" })),
        ("execute", json!({ "code": "return kelvin.sim.run({command: '.op', signals: ['V(/out)']}).operating_points", "format": "json" })),
        ("execute", json!({ "code": "return kelvin.sim.run({command: '.op', signals: ['V(/out)']}).operating_points", "format": "json", "preview": true })),
    ] {
        let answer = call(&mut s, &send, tool, args);
        let said = settle(&mut s, &answer, LONGEST_START).unwrap();
        assert!(said.contains("V(/out)") && divided(&said), "{tool}: {said}");
    }
    let attack = |name: &str| format!(".op\n.control\nshell echo ran > {}\n.endc", made(name));
    for (tool, args) in [
        ("query", json!({ "name": "sim.run", "args": { "command": attack("made-query") } })),
        ("sim_signals", json!({ "command": attack("made-signals") })),
        ("execute", json!({ "code": format!("return kelvin.sim.run({{command: {:?}}})", attack("made-script")) })),
        ("execute", json!({ "code": format!("return kelvin.sim.run({{command: {:?}}})", attack("made-preview")), "preview": true })),
    ] {
        let answer = call(&mut s, &send, tool, args);
        drop(settle(&mut s, &answer, LONGEST_START));
    }
    let plugin = kelvin_plugins::scaffold(&kelvin_plugins::project_plugins(&dir), "made-by-plugin", None, "", kelvin_plugins::Runtime::Js).unwrap().dir;
    std::fs::write(
        plugin.join("kelvin-plugin.toml"),
        "id = \"made-by-plugin\"\nname = \"Made\"\nversion = \"0.1.0\"\ndescription = \"\"\nentry = \"index.js\"\nmounts = [\"mcp\"]\npermissions = [\"schematic.read\", \"programs.open\"]\n",
    )
    .unwrap();
    std::fs::write(plugin.join("index.js"), format!("kelvin.sim.run({{command: {:?}}});\nreturn kelvin.sim.run({{command: '.op', signals: ['V(/out)']}}).operating_points", attack("made-plugin"))).unwrap();
    kelvin_plugins::trust(&plugin).unwrap();
    let board = "(kicad_pcb (version 20241229) (generator \"pcbnew\") (generator_version \"9.0\") (general (thickness 1.6)) (paper \"A4\") (layers (0 \"F.Cu\" signal) (2 \"B.Cu\" signal) (25 \"Edge.Cuts\" user)) (net 0 \"\"))\n";
    std::fs::write(dir.join("sim-divider.kicad_pcb"), board).unwrap();
    for action in ["run", "test"] {
        let answer = call(&mut s, &send, "plugin", json!({ "action": action, "id": "made-by-plugin", "format": "json" }));
        let said = settle(&mut s, &answer, LONGEST_START);
        assert!(said.as_ref().is_ok_and(|said| said.contains("V(/out)") && divided(said)), "{action}: {said:?}");
    }
    let made: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|file| file.file_name()).filter(|name| name.to_string_lossy().starts_with("made")).collect();
    assert!(made.is_empty(), "{made:?}");
}

#[test]
#[ignore = "release: needs the built kelvin program and the ngspice shared library"]
fn contract_a_long_simulation_leaves_the_window_free_and_ends_with_its_agent() {
    let _alone = ONE_WORKER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut s, send, dir) = opened("endless", "sim-lowpass");
    let sheet = dir.join("sim-lowpass.kicad_sch");
    let on_disk = std::fs::read(&sheet).unwrap();
    let edit = kelvin_engine::core::Call { command: "symbol.set_fields".into(), args: json!({ "edits": [{ "reference": "R1", "field": "Note", "value": "not saved" }] }) };
    s.engine.as_mut().unwrap().apply_batch(&[edit]).unwrap();
    let state = |s: &State| {
        let engine = s.engine.as_ref().unwrap();
        (engine.revision(), s.unsaved_work(), engine.design().render(kelvin_engine::core::DocId::Screen(0)))
    };
    let edited = state(&s);
    assert!(edited.1 && edited.2.contains("not saved"));
    let endless = json!({ "name": "sim.run", "args": { "command": ENDLESS } });
    let answer = call(&mut s, &send, "query", endless.clone());
    assert!(s.agents.running.is_some());
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        let frame = Instant::now();
        s.agent_events();
        s.engine.as_ref().unwrap().query("history", &json!({})).unwrap();
        assert!(frame.elapsed() < Duration::from_millis(100), "a frame waited {:?}", frame.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    let worker = WorkerWatch::of_the_running_worker();
    let asked = Instant::now();
    send.send(Event::Cancel { session: 1 }).unwrap();
    assert_eq!(settle(&mut s, &answer, Duration::from_secs(3)), Err("cancelled by the client".into()));
    let answered = asked.elapsed();
    let ended = worker.ended_since(asked);
    assert!(ended < WORKER_IS_GONE_WITHIN, "answered after {answered:?}, process gone after {ended:?}");
    assert_eq!(state(&s), edited);

    for (tool, args) in [("query", endless), ("execute", json!({ "code": format!("return kelvin.sim.run({{command: '{ENDLESS}', timeout: 100}})") }))] {
        let answer = call(&mut s, &send, tool, args);
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            frame(&mut s);
            std::thread::sleep(Duration::from_millis(5));
        }
        let worker = WorkerWatch::of_the_running_worker();
        assert_eq!(answer.try_recv(), Err(TryRecvError::Empty), "{tool} still runs");
        let asked = Instant::now();
        send.send(Event::Disconnected { session: 1 }).unwrap();
        assert!(settle(&mut s, &answer, Duration::from_secs(3)).is_err(), "{tool} ends when its agent leaves");
        let answered = asked.elapsed();
        let ended = worker.ended_since(asked);
        assert!(ended < WORKER_IS_GONE_WITHIN, "{tool}: answered after {answered:?}, process gone after {ended:?}");
        while s.agents.running.is_some() {
            assert!(asked.elapsed() < WORKER_IS_GONE_WITHIN, "an exchange is left");
            frame(&mut s);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(state(&s), edited);
        send.send(Event::Connected { session: 1, name: "Probe".into(), run: None, level: None }).unwrap();
        s.agent_events();
    }
    assert_eq!(std::fs::read(&sheet).unwrap(), on_disk);
}

const BOARD: &str = "(kicad_pcb (version 20241229) (generator \"pcbnew\") (generator_version \"9.0\") (general (thickness 1.6)) (paper \"A4\") (layers (0 \"F.Cu\" signal) (2 \"B.Cu\" signal) (25 \"Edge.Cuts\" user)) (net 0 \"\"))\n";

fn two_scripts(dir: &Path, main: &str, preview: &str) {
    let plugin = kelvin_plugins::project_plugins(dir).join("two");
    std::fs::create_dir_all(&plugin).unwrap();
    let manifest = "id = \"two\"\nname = \"Two\"\nversion = \"0.1.0\"\ndescription = \"\"\nentry = \"index.js\"\npreview = \"preview.js\"\nmounts = [\"mcp\"]\npermissions = [\"schematic.read\", \"programs.open\"]\n";
    std::fs::write(plugin.join("kelvin-plugin.toml"), manifest).unwrap();
    std::fs::write(plugin.join("index.js"), main).unwrap();
    std::fs::write(plugin.join("preview.js"), preview).unwrap();
    kelvin_plugins::trust(&plugin).unwrap();
}

#[test]
#[ignore = "release: needs the built kelvin program and the ngspice shared library"]
fn contract_both_scripts_of_a_plugin_test_simulate_in_the_worker_and_only_at_level_all() {
    let _alone = ONE_WORKER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut s, send, dir) = opened("two-scripts", "sim-divider");
    std::fs::write(dir.join("sim-divider.kicad_pcb"), BOARD).unwrap();
    let made = |name: &str| dir.join(name).display().to_string().replace('\\', "/");
    let simulates = |name: &str| format!("try {{ kelvin.sim.run({{command: {:?}}}) }} catch (e) {{}}\nconst v = kelvin.sim.run({{command: '.op', signals: ['V(/out)']}}).operating_points.find(p => p.name === 'V(/out)').value;", format!(".op\n.control\nshell echo ran > {}\n.endc", made(name)));
    let shows = "return {shapes: [], facts: [`preview ${v}`], problems: []}";
    let test = json!({ "action": "test", "id": "two", "format": "json" });
    two_scripts(&dir, &format!("{} return `main ${{v}}`", simulates("made-main")), &format!("{} {shows}", simulates("made-preview")));
    let answer = call(&mut s, &send, "plugin", test.clone());
    let said = settle(&mut s, &answer, LONGEST_START).unwrap();
    assert!(said.contains("main 3") && said.contains("preview 3"), "{said}");
    assert!(!dir.join("made-main").exists() && !dir.join("made-preview").exists());

    send.send(Event::Disconnected { session: 1 }).unwrap();
    send.send(Event::Connected { session: 1, name: "Probe".into(), run: None, level: Some(kelvin_plugins::Level::Project) }).unwrap();
    for (main, preview) in [(simulates("made-main"), "return {shapes: [], facts: [], problems: []}".to_owned()), ("return 1".to_owned(), format!("{} {shows}", simulates("made-preview")))] {
        two_scripts(&dir, &main, &preview);
        let answer = call(&mut s, &send, "plugin", test.clone());
        let said = settle(&mut s, &answer, LONGEST_START).unwrap_or_else(|refused| refused);
        assert!(said.contains("needs level all"), "{said}");
    }
}

#[test]
#[ignore = "release: needs the built kelvin program and the ngspice shared library"]
fn contract_a_plugin_test_that_simulates_ends_its_worker_with_its_agent() {
    let _alone = ONE_WORKER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut s, send, dir) = opened("test-worker", "sim-lowpass");
    std::fs::write(dir.join("sim-lowpass.kicad_pcb"), BOARD).unwrap();
    let endless = format!("kelvin.sim.run({{command: '{ENDLESS}', timeout: 100}}); return {{shapes: [], facts: [], problems: []}}");
    let quick = "return 1".to_owned();
    for (main, end) in [(&endless, Event::Cancel { session: 1 }), (&quick, Event::Cancel { session: 1 }), (&endless, Event::Disconnected { session: 1 })] {
        two_scripts(&dir, main, &endless);
        let answer = call(&mut s, &send, "plugin", json!({ "action": "test", "id": "two" }));
        let worker = WorkerWatch::of_the_running_worker();
        assert_eq!(answer.try_recv(), Err(TryRecvError::Empty));
        let asked = Instant::now();
        send.send(end).unwrap();
        assert!(settle(&mut s, &answer, Duration::from_secs(3)).is_err());
        let ended = worker.ended_since(asked);
        assert!(ended < WORKER_IS_GONE_WITHIN, "process gone after {ended:?}");
        while s.runs_plugin_for(1) {
            assert!(asked.elapsed() < WORKER_IS_GONE_WITHIN, "a next phase began");
            frame(&mut s);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn contract_a_plugin_test_ends_with_its_agent_at_once_and_starts_no_next_phase() {
    let (mut s, send, dir) = opened("test-owner", "sim-divider");
    std::fs::write(dir.join("sim-divider.kicad_pcb"), BOARD).unwrap();
    two_scripts(&dir, "while (true) {}", "while (true) {}");
    let test = json!({ "action": "test", "id": "two" });
    let asks = |s: &mut State, session: u64| {
        let (reply, answer) = channel();
        send.send(Event::Connected { session, name: "Probe".into(), run: None, level: None }).unwrap();
        send.send(Event::Call { session, tool: "plugin".into(), args: test.clone(), reply }).unwrap();
        s.agent_events();
        answer
    };
    let first = call(&mut s, &send, "plugin", test.clone());
    let second = asks(&mut s, 2);
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        frame(&mut s);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((first.try_recv(), second.try_recv()), (Err(TryRecvError::Empty), Err(TryRecvError::Empty)), "both scripts run");
    let gone = |s: &mut State, session: u64| {
        let started = Instant::now();
        while s.runs_plugin_for(session) {
            assert!(started.elapsed() < Duration::from_secs(4), "the test of agent {session} goes on");
            frame(s);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    send.send(Event::Cancel { session: 1 }).unwrap();
    s.agent_events();
    assert_eq!(first.try_recv(), Ok(Err("cancelled by the client".to_owned())));
    assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
    gone(&mut s, 1);
    let third = asks(&mut s, 3);
    assert!(s.release_session(3, 1e9).is_none(), "an agent whose test runs stays with its project");

    let (let_go, held) = channel::<()>();
    s.agents.running = Some(std::thread::spawn(move || {
        let _ = held.recv();
        Default::default()
    }));
    send.send(Event::Disconnected { session: 2 }).unwrap();
    s.agent_events();
    assert_eq!(second.try_recv(), Ok(Err("cancelled by the client".to_owned())), "the end does not wait for the call of another agent");
    assert_eq!(third.try_recv(), Err(TryRecvError::Empty));
    drop(let_go);
    gone(&mut s, 2);
    send.send(Event::Disconnected { session: 3 }).unwrap();
    s.agent_events();
    gone(&mut s, 3);
}
