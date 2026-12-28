//! Regenerate the platform icons from the same SVG used by the window.
use anyhow::Result;
use std::fs;
fn main() -> Result<()> {
    let svg = include_str!("../packaging/tamus.svg");
    let mut icns = Vec::new();
    let mut ico = vec![0, 0, 1, 0, 5, 0];
    let mut bodies = vec![];
    for (kind, side) in [
        ("icp4", 16),
        ("icp5", 32),
        ("icp6", 64),
        ("ic07", 128),
        ("ic08", 256),
        ("ic09", 512),
        ("ic10", 1024),
    ] {
        let pix = tamus::render::pixmap(svg, side as f32 / 256.)?;
        let data = pix.encode_png()?;
        let len = data.len() as u32;
        icns.extend_from_slice(kind.as_bytes());
        icns.extend_from_slice(&(len + 8).to_be_bytes());
        icns.extend_from_slice(&data);
        if side <= 256 {
            ico.extend_from_slice(&[side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
            ico.extend_from_slice(&len.to_le_bytes());
            ico.extend_from_slice(&(86 + bodies.len() as u32).to_le_bytes());
            bodies.extend_from_slice(&data);
        }
        if side == 512 {
            fs::write("packaging/tamus.png", data)?;
        }
    }
    ico.extend_from_slice(&bodies);
    let mut apple = b"icns".to_vec();
    apple.extend_from_slice(&(icns.len() as u32 + 8).to_be_bytes());
    apple.extend_from_slice(&icns);
    fs::write("packaging/tamus.ico", ico)?;
    fs::write("packaging/tamus.icns", apple)?;
    Ok(())
}
