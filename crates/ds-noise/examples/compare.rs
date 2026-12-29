//! Print a field's values at fixed points, so the game's own code can be compared against it.
//!
//! Usage: cargo run -q -p ds-noise --example compare -- <low> <high>

use ds_noise::vanilla::VanillaField;
use ds_noise::xoroshiro::Xoroshiro;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let low: u64 = arguments.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    let high: u64 = arguments.next().and_then(|v| v.parse().ok()).unwrap_or(2);
    let mut stream = Xoroshiro::new(low, high);
    let field = VanillaField::new(&mut stream);
    let (ox, oy, oz, perms) = field.debug_state();
    println!("offsets {ox} {oy} {oz}");
    println!("perms {perms:?}");
    for (x, y, z) in [
        (1.5, 2.5, 3.5),
        (0.0, 0.0, 0.0),
        (12.25, 64.5, -7.75),
        (100.125, 0.5, 33.0),
    ] {
        println!("{:.17} at {x},{y},{z}", field.get(x, y, z));
    }
}
