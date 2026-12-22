use kelvin_engine::pcb::layer::{B_CU, F_CU};
use kelvin_engine::xray::{DcResult, LayerField, Link, PinRef, PinResult, PinRole, Setup, Supply};

use super::picture::{Unit, board_picture};

fn triangle(net: &str, volts: [f64; 3]) -> LayerField {
    LayerField {
        net: net.to_string(),
        layer: "F.Cu".to_string(),
        layer_id: F_CU,
        points: vec![[0, 0], [1000, 0], [0, 1000]],
        triangles: vec![[0, 1, 2]],
        volts: volts.to_vec(),
        amps_per_mm2: vec![1.0],
        watts: vec![0.0],
    }
}

fn pin(reference: &str, pad: &str, net: &str, role: PinRole, volts: f64, drop: Option<f64>) -> PinResult {
    PinResult { pin: PinRef::new(reference, pad), net: net.to_string(), role, at: [0, 0], volts: Some(volts), amps: 0.1, drop }
}

#[test]
fn a_net_behind_a_series_part_is_measured_from_the_supply_that_feeds_the_part() {
    let dc = DcResult {
        layers: vec![triangle("+5V", [5.0, 4.99, 4.98]), triangle("+5V_SW", [4.95, 4.94, 4.93]), triangle("GND", [0.0, 0.002, 0.004])],
        pins: vec![
            pin("J1", "1", "+5V", PinRole::Supply, 5.0, None),
            pin("FB1", "1", "+5V", PinRole::Link, 4.98, None),
            pin("FB1", "2", "+5V_SW", PinRole::Link, 4.95, None),
            pin("U1", "1", "+5V_SW", PinRole::Load, 4.93, Some(0.07)),
        ],
        ..DcResult::default()
    };
    let setup = Setup {
        supplies: vec![Supply { pins: vec![PinRef::new("J1", "1")], volts: 5.0, return_pins: Vec::new(), sense: None, guessed: None, source: String::new() }],
        links: vec![Link { part: "FB1".to_string(), a: vec![PinRef::new("FB1", "1")], b: vec![PinRef::new("FB1", "2")], ohms: 0.1, guessed: None, source: String::new() }],
        ..Setup::default()
    };
    let picture = board_picture(&dc, &setup);
    let value = |net: &str| picture.patches.iter().find(|patch| patch.net == net).and_then(|patch| patch.values.get(2).copied());
    let close = |found: Option<f64>, wanted: f64| assert!(found.is_some_and(|found| (found - wanted).abs() < 1e-6), "{found:?} is not {wanted}");
    close(value("+5V"), 20.0);
    close(value("+5V_SW"), 70.0);
    close(value("GND"), 4.0);
    assert_eq!(picture.unit, Unit::Millivolts);
    assert!((picture.high - 70.0).abs() < 1e-6, "{}", picture.high);
}

#[test]
fn the_value_under_the_pointer_is_the_weighted_mean_of_the_corners_of_the_top_layer() {
    let mut below = triangle("A", [3.0, 3.0, 3.0]);
    below.layer_id = B_CU;
    let dc = DcResult {
        layers: vec![below, triangle("B", [3.0, 2.9, 2.7])],
        pins: vec![pin("J1", "1", "A", PinRole::Supply, 3.0, None), pin("J2", "1", "B", PinRole::Supply, 3.0, None)],
        ..DcResult::default()
    };
    let picture = board_picture(&dc, &Setup::default());
    let (value, patch) = picture.value_at([250.0, 250.0], F_CU).expect("inside both triangles");
    assert_eq!(patch.net, "B");
    assert!((value - 100.0).abs() < 1e-6, "0.5 * 0 + 0.25 * 100 + 0.25 * 300 mV, found {value}");
    assert_eq!(picture.value_at([250.0, 250.0], B_CU).map(|(_, patch)| patch.net.as_str()), Some("A"));
    assert!(picture.value_at([900.0, 900.0], F_CU).is_none());
}
