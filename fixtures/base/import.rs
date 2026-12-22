fn import(layers: &mut Vec<u32>, id: u32, valid: bool) {
    if valid {
        layers.push(id);
    }
}
