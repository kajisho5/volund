//! Tells the story without a window, and writes each picture to a file. Where a window comes in, see README.md

mod panel;

use panel::{Level, settle, tell};
use std::io;
use std::path::Path;
use volund::surface::{LIGHT, Surface, add_typeface};

/// The steps of the story, in words
const STORY: [&str; 8] = ["the first picture", "pressed and dragged", "the window loses the focus", "a key it does not use", "the dark colors", "at 200 %", "wider", "a name in Japanese"];

fn main() -> io::Result<()> {
    let mut words = std::env::args().skip(1);
    let folder = words.next().unwrap_or_else(|| "pictures".into());
    if let Some(file) = words.next() {
        assert!(add_typeface(std::fs::read(&file)?), "{file} is not a typeface that can be used");
    }
    std::fs::create_dir_all(&folder)?;

    let mut panel = Surface::new(Level::new("Threshold"), LIGHT, 1.0);
    let mut pixels = Vec::new();
    for (n, what) in STORY.iter().enumerate() {
        tell(&mut panel, n);
        let painted = match settle(&mut panel, &mut pixels) {
            Some(area) => format!("painted {} x {} at {}, {}", area.width, area.height, area.x, area.y),
            None => "nothing to paint".into(),
        };
        let (width, height) = panel.size();
        println!("{n} {what}: {width} x {height}, {painted}");
        // an image in the PAM format: a few words, then red, green, blue and 255 for each pixel
        let mut file = format!("P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        file.extend(pixels.iter().flat_map(|pixel| pixel.to_le_bytes()));
        std::fs::write(Path::new(&folder).join(format!("{n}.pam")), file)?;
    }
    println!("{}", volund::draw::Piece::says(panel.piece()));
    Ok(())
}
