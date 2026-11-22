#[tokio::main]
async fn main() -> std::process::ExitCode {
    backend::run(backend::Role::Worker).await
}
