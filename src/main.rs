fn main() {
    let code = lizardrs::cli::main();
    if code != 0 {
        std::process::exit(code);
    }
}
