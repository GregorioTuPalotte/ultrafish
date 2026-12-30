mod analyzer;
mod classify;
mod combo;
mod config;
mod hud;
mod proxy;
mod score;
mod stream;
mod sys;

const HELP: &str = "fish-style-hud: a style meter docked under your Fish session

  fish-style-hud                  start fish with the HUD
  fish-style-hud -- CMD [ARGS]    wrap another program (testing)
  fish-style-hud explain 'LINE'   show how a command line would be scored";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (program, rest): (String, Vec<String>) = match args.first().map(String::as_str) {
        None => ("fish".into(), vec![]),
        Some("--") if args.len() > 1 => (args[1].clone(), args[2..].to_vec()),
        Some("explain") if args.len() > 1 => return explain(&args[1..].join(" ")),
        _ => {
            println!("{HELP}");
            return;
        }
    };
    if std::env::var_os("FISH_STYLE_HUD").is_some() {
        eprintln!("fish-style-hud: already running in this session");
        std::process::exit(1);
    }
    if !sys::is_tty(0) || !sys::is_tty(1) {
        eprintln!("fish-style-hud: needs an interactive terminal");
        std::process::exit(1);
    }
    match proxy::run(&program, &rest) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("fish-style-hud: {e}");
            std::process::exit(1);
        }
    }
}

fn explain(line: &str) {
    let parsed = analyzer::analyze(line);
    if classify::is_risky(&parsed) {
        println!("RISKY: no points");
        return;
    }
    let (cfg, _) = config::Config::load();
    let mut game = score::Game::default();
    let gain = game.record(line, 0, std::time::Instant::now(), &cfg);
    for t in &game.tags {
        println!("+ {}", t.label());
    }
    println!("COMBO x{}  +{gain}", game.combo.level.max(1));
}
