//! `dawsu-helper`: the Claude Code side of the GUI Test Helper channel (see `dawsu_test_helper::cli`).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = dawsu_test_helper::cli::run(&args, &mut std::io::stdin().lock(), &mut std::io::stdout().lock(), &mut std::io::stderr().lock());
    std::process::exit(code);
}
