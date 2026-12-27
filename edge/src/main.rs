fn main() -> std::io::Result<()> {
    sensation_edge::cli(&std::env::args().skip(1).collect::<Vec<_>>())
}
