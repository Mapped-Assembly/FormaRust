//! Export the same PR4 reconstruction as the offline browser.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Expected new output directory")?,
    );
    let files = forma_core::guided::cad::radial::pump::build()?;
    std::fs::create_dir(&dir)?;
    for (name, data) in files {
        std::fs::write(dir.join(name), data)?;
    }
    Ok(())
}
