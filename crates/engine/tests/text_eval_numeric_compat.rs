// Port of KiCad 10.0.8 qa/tests/common/text_eval/test_text_eval_numeric_compat.cpp (suite TextEvalNumericCompat).
use kelvin_engine::libeval::units::EdaUnits;
use kelvin_engine::text_eval::ExpressionEvaluator;

fn close(text: &str, expected: f64, percent: f64) {
    let actual: f64 = text.parse().unwrap_or(0.0);
    let diff = (actual - expected).abs();
    assert!(diff <= percent / 100.0 * actual.abs() && diff <= percent / 100.0 * expected.abs(), "{text} is not close to {expected}");
}

#[test]
fn text_eval_unit_cases() {
    let cases: [(&str, fn()); 4] = [
        ("unit_mixing_expectations", || {
            let mut evaluator = ExpressionEvaluator::with_units(EdaUnits::Mm);
            assert_eq!(evaluator.evaluate("@{2 + 3}"), "5");
            assert_eq!(evaluator.evaluate("@{(1 + 2) * 3}"), "9");
            close(&evaluator.evaluate("@{25.4 + 12.7}"), 38.1, 0.01);
            evaluator.set_variable("inch_in_mm", 25.4);
            evaluator.set_variable("mil_in_mm", 0.0254);
            assert_eq!(evaluator.evaluate("@{${inch_in_mm} + ${mil_in_mm}}"), "25.4254");
            evaluator.set_variable("mm_part", 1.0);
            evaluator.set_variable("in_part", 25.4);
            assert_eq!(evaluator.evaluate("@{${mm_part} + ${in_part}}"), "26.4");
            evaluator.set_variable("one_inch", 25.4);
            evaluator.set_variable("thousand_mils", 25.4);
            assert_eq!(evaluator.evaluate("@{${one_inch} + ${thousand_mils}}"), "50.8");
            assert_eq!(evaluator.evaluate("@{1mm}"), "1");
            assert_eq!(evaluator.evaluate("@{1in}"), "25.4");
            assert_eq!(evaluator.evaluate("@{1000mil}"), "25.4");
            assert_eq!(evaluator.evaluate("@{1mm + 1in}"), "26.4");
            assert_eq!(evaluator.evaluate("@{1in + 1000mil}"), "50.8");
            assert_eq!(evaluator.evaluate("@{10mm + 0.5in + 500mil}"), "35.4");
            assert_eq!(evaluator.evaluate("@{1 mm}"), "1");
            assert_eq!(evaluator.evaluate("@{1 in}"), "25.4");
            evaluator.set_variable("width", 10.0);
            assert_eq!(evaluator.evaluate("@{${width}mm + 1in}"), "35.4");
            assert_eq!(evaluator.evaluate("@{${width} * 1mm + 1in}"), "35.4");
            let mut evaluator_inch = ExpressionEvaluator::with_units(EdaUnits::Inch);
            assert_eq!(evaluator_inch.evaluate("@{1in}"), "1");
            assert_eq!(evaluator_inch.evaluate("@{25.4mm}"), "1");
        }),
        ("actual_unit_parsing", || {
            let mut evaluator = ExpressionEvaluator::with_units(EdaUnits::Mm);
            let cases = [
                ("@{2+3}", "5"),
                ("@{1}", "1"),
                ("@{1in}", "25.4"),
                ("@{1mil}", "0.0254"),
                ("@{1mm}", "1"),
                ("@{1000mil}", "25.4"),
                ("@{1mm + 1in}", "26.4"),
                ("@{1in + 1000mil}", "50.8"),
                ("@{10mm + 0.5in + 500mil}", "35.4"),
                ("@{1 mm}", "1"),
                ("@{1cm}", "10"),
                ("@{1000um}", "1"),
                ("@{1\"}", "25.4"),
            ];
            for (input, expected) in cases {
                assert_eq!(evaluator.evaluate(input), expected, "{input}");
            }
            close(&evaluator.evaluate("@{(1in + 500mil) * 2}"), 76.2, 0.001);
            let mut evaluator_inch = ExpressionEvaluator::with_units(EdaUnits::Inch);
            assert_eq!(evaluator_inch.evaluate("@{1in}"), "1");
            close(&evaluator_inch.evaluate("@{25.4mm}"), 1.0, 0.1);
            assert_eq!(evaluator_inch.evaluate("@{1in + 1000mil}"), "2");
        }),
        ("unit_parsing_edge_cases", || {
            let mut evaluator = ExpressionEvaluator::with_units(EdaUnits::Mm);
            evaluator.evaluate("@{1xyz}");
            let cases = [("@{25.4}", "25.4"), ("@{0mm}", "0"), ("@{0in}", "0"), ("@{2.54cm}", "25.4"), ("@{0.5in}", "12.7"), ("@{1um}", "0.001")];
            for (input, expected) in cases {
                assert_eq!(evaluator.evaluate(input), expected, "{input}");
            }
        }),
        ("unit_parsing_priority", || {
            let mut evaluator = ExpressionEvaluator::with_units(EdaUnits::Mm);
            let cases = [
                ("@{40mil}", 1.016),
                ("@{10mm}", 10.0),
                ("@{1000um}", 1.0),
                ("@{1mm + 40mil}", 2.016),
                ("@{1k}", 1000.0),
                ("@{40m}", 0.04),
                ("@{100thou}", 2.54),
            ];
            for (input, expected) in cases {
                close(&evaluator.evaluate(input), expected, 0.01);
            }
        }),
    ];
    for (label, case) in cases {
        if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case)) {
            let message = payload.downcast_ref::<&str>().map(|text| (*text).to_owned()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default();
            panic!("{label}: {message}");
        }
    }
}

#[test]
fn rkm_component_values() {
    let cases = [("@{330R/2}", 165.0), ("@{3k3/2}", 1650.0), ("@{3M3}", 3.3e6), ("@{4F7}", 4.7), ("@{3E3}", 3000.0), ("@{1E+sqrt(4)}", 1e18)];
    for (input, expected) in cases {
        let mut evaluator = ExpressionEvaluator::new();
        let result = evaluator.evaluate(input);
        assert!(!evaluator.has_errors(), "{input}");
        close(&result, expected, 0.01);
    }
    let mut evaluator = ExpressionEvaluator::new();
    evaluator.evaluate("@{1Rin}");
    assert!(evaluator.has_errors());
}
