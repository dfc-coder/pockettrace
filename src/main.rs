use anyhow::{Result, bail};

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None | Some("serve") => {
            if args.next().is_some() {
                bail!("usage: pockettrace [serve]");
            }
            pockettrace::http::serve()
        }
        _ => bail!("usage: pockettrace [serve]"),
    }
}
