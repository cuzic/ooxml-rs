use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    match a[2].as_str() {
        "analyze" => println!("{}", serde_json::to_string_pretty(&tplspike::analyze(bytes).unwrap()).unwrap()),
        "render" => {
            let data: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[3]).unwrap()).unwrap();
            let t = Instant::now();
            let out = tplspike::render(bytes, &data).unwrap();
            eprintln!("render: {} slides in {:?}, {} bytes", data["slides"].as_array().unwrap().len(), t.elapsed(), out.len());
            std::fs::write(&a[4], out).unwrap();
        }
        _ => panic!(),
    }
}
