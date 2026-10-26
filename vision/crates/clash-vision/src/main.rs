//! clash-vision: trained detectors for attack-video frames (see docs/VISION_PLAN.md).

mod smoke;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("smoke") => smoke::run(args.get(1).map(String::as_str).unwrap_or("gpu")),
        _ => Err("usage: clash-vision smoke [gpu|cpu]".to_owned()),
    };
    // Exit directly: Burn 0.22.1 CUDA worker threads panic if the context is
    // torn down by normal shutdown after the work has finished.
    match result {
        Ok(()) => std::process::exit(0),
        Err(error) => {
            eprintln!("clash-vision: {error}");
            std::process::exit(1);
        }
    }
}
