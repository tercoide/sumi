//! Lee un proyecto de sumi-e, lo escribe dos veces y muestra la primera línea donde difieren las dos escrituras.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (p, _) = sumi_file::sumie::load(std::path::Path::new(&a[1])).unwrap();
    let t1 = sumi_file::sumie::to_json(&p).unwrap();
    let (p2, _) = sumi_file::sumie::load_bytes(t1.as_bytes()).unwrap();
    let t2 = sumi_file::sumie::to_json(&p2).unwrap();
    for (i, (x, y)) in t1.lines().zip(t2.lines()).enumerate() {
        if x != y {
            let j = x.chars().zip(y.chars()).position(|(a, b)| a != b).unwrap_or(0);
            let cut = |s: &str| s.chars().skip(j.saturating_sub(150)).take(300).collect::<String>();
            println!("line {i}:\n{}\n{}", cut(x), cut(y));
            return;
        }
    }
    println!("the same");
}
