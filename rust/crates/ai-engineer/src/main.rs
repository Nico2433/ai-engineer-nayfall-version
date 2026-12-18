//! The console program: all of it is `ai_engineer::console` (the desktop program runs the same code as `<program> cli <args>`).
#[tokio::main(flavor = "current_thread")]
async fn main() {
    ai_engineer::console::run(std::env::args().skip(1).collect()).await
}
