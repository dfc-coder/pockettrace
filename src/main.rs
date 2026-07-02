fn main() {
    if let Err(err) = pockettrace::cli::run(std::env::args()) {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}
