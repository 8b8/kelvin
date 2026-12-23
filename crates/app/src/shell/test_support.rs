use std::path::Path;

use super::State;

pub(crate) fn opened(project: impl AsRef<Path>) -> State {
    let mut s = State::blank();
    s.open_for_test(project.as_ref());
    s
}

pub(crate) fn run_cases(cases: &[(&str, fn())]) {
    for (label, case) in cases {
        if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(*case)) {
            let message = payload.downcast_ref::<String>().map(String::as_str).or_else(|| payload.downcast_ref::<&str>().copied()).unwrap_or_default();
            panic!("{label}: {message}");
        }
    }
}
