fn main() {
    let path = std::env::args().nth(1).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    match ds_json::parse(&text) {
        Ok(value) => {
            if let Some(map) = value.as_object() {
                for (key, value) in map {
                    println!("{key} => {value:?}");
                }
            } else {
                println!("not an object: {value:?}");
            }
        }
        Err(error) => println!("error: {error}"),
    }
}
