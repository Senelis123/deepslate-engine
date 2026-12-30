use ds_noise::legacy::LegacyRandom;

fn main() {
    let mut random = LegacyRandom::new(1);
    println!(
        "int1 {} int1 {} int16 {}",
        random.next_int_bounded(1),
        random.next_int_bounded(1),
        random.next_int_bounded(16)
    );
    let mut second = LegacyRandom::new(1);
    let mut line = String::from("draws");
    for _ in 0..8 {
        line.push(' ');
        line.push_str(&second.next_int_bounded(1000).to_string());
    }
    println!("{line}");
}
