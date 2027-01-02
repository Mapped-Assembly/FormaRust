//! Exercise the installed command and independent M0 scorer in the MuJoCo CI job.
#![cfg(feature = "mujoco")]

#[test]
fn coupled_power_loop() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/winch/verify_drive.py");
    let status = std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_forma-service"))
        .status()
        .expect("run independent M0 oracle");
    assert!(status.success());
}
