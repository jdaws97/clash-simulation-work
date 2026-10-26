//! Run crate-local offline review commands without linking the full workspace CLI.
fn main() -> std::io::Result<()> {
    clash_vidmine::run(std::env::args().skip(1).collect())
}
