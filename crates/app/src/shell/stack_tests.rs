use super::{State, setup};

#[test]
fn a_helper_launch_does_not_count_as_a_start() {
    let mut s = State::blank();
    s.support.helper_launch = true;
    setup(&mut s, std::sync::Arc::new(|| {}));
    assert!(s.agents.port.is_none(), "a helper launch does not listen on the attach port");
    assert!(s.support.due.is_none(), "a helper launch does not count as a start");
}
