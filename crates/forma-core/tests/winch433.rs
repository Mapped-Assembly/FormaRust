//! Run with cargo test -p forma-core --test winch433 -- --ignored
use forma_core::capabilities::Host;

#[test]
#[ignore = "433 M2: enable with the coupled execution adapter"]
fn coupled_drive_is_discoverable() {
    let report = Host::Native(Some("test")).report(None);
    let op = &report["operations"]["physics.electromechanical"];
    assert_eq!(op["available"], true, "missing coupled drive: {report}");
    assert_eq!(op["kind"], "measured_physics");
}
