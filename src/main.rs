fn main() {
    if let Err(err) = pockettrace::cli::run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}
