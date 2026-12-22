//! Build an offline radial stress case for native execution.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(
        args.next()
            .ok_or("Expected output directory, bank count, degrees/s and mode")?,
    );
    let files = forma_core::guided::cad::radial::build(
        args.next().ok_or("Missing bank count")?.parse()?,
        args.next().ok_or("Missing speed")?.parse()?,
        &args.next().ok_or("Missing fault mode")?,
    )?;
    std::fs::create_dir(&dir)?;
    for (name, data) in files {
        std::fs::write(dir.join(name), data)?;
    }
    Ok(())
}
