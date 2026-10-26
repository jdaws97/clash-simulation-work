//! Make a small reference sheet from the existing reviewed portrait library.
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

fn main() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates/icons");
    let mut names = BTreeMap::new();
    let mut paths = fs::read_dir(root)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    for path in paths {
        if path.extension().is_some_and(|s| s == "txt") {
            let stem = path.file_stem().unwrap().to_string_lossy();
            names
                .entry(stem.split("--").next().unwrap().to_owned())
                .or_insert(path);
        }
    }
    let height = names.len().div_ceil(10) * 100;
    let mut pixels = vec![0_u8; 800 * height * 3];
    for (i, (name, path)) in names.into_iter().enumerate() {
        println!("{i}\t{name}");
        let feature = fs::read_to_string(path)?
            .split_whitespace()
            .map(|s| s.parse::<u8>().map_err(io::Error::other))
            .collect::<io::Result<Vec<_>>>()?;
        for y in 0..80 {
            for x in 0..64 {
                let from = (y / 4 * 16 + x / 4) * 3;
                let to = ((i / 10 * 100 + y) * 800 + i % 10 * 80 + x) * 3;
                pixels[to..to + 3].copy_from_slice(&feature[from..from + 3]);
            }
        }
    }
    let mut file = fs::File::create("local/evidence/web-videos/va1/reference.ppm")?;
    write!(file, "P6\n800 {height}\n255\n")?;
    file.write_all(&pixels)
}
