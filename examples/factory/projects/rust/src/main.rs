use std::io::{self, Read};

fn total(input: &str) -> i64 {
    input
        .split_whitespace()
        .map(|s| s.parse::<i64>().unwrap())
        .sum()
}

fn main() {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).unwrap();
    println!("{}", total(&text));
}

#[test]
fn includes_refunds() {
    assert_eq!(total("25 -3"), 22);
}
