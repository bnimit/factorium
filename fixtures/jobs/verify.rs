fn main() {
    let mut layers = vec![];
    import(&mut layers, 7, false);
    assert!(layers.is_empty());
    import(&mut layers, 7, true);
    import(&mut layers, 7, true);
    assert_eq!(layers, [7]);
    import(&mut layers, 8, true);
    assert_eq!(layers, [7, 8]);
    println!("PASS");
}
