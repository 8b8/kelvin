use std::panic::{AssertUnwindSafe, catch_unwind};

pub(crate) fn run_cases(cases: &[(&str, fn())]) {
    for (label, case) in cases {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(case)) {
            let message = payload.downcast_ref::<String>().map(String::as_str).or_else(|| payload.downcast_ref::<&str>().copied()).unwrap_or("panic");
            panic!("{label}: {message}");
        }
    }
}
