//! Run with cargo test -p forma-core --test winch433
use forma_core::capabilities::Host;

#[test]
fn coupled_drive_is_discoverable() {
    for host in [Host::Native(None), Host::Wasm] {
        assert!(host.report(None)["operations"]["physics.electromechanical"].is_null());
    }
    let report = Host::Native(Some("test")).report(None);
    let op = &report["operations"]["physics.electromechanical"];
    assert_eq!(op["available"], true, "missing coupled drive: {report}");
    assert_eq!(op["kind"], "measured_physics");
}
