#[tokio::main]
async fn main() -> std::process::ExitCode {
    (weir_cli::main().await as u8).into()
}
