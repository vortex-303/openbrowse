use anyhow::Result;
use clap::{Parser, Subcommand};
use openbrowse::{browser, chrome_native, config, image_fit, ocr};

#[derive(Parser)]
#[command(
    name = "openbrowse",
    version,
    about = "OpenBrowse — browser engine and MCP server for coding agents"
)]
struct Cli {
    /// Legacy alias for `openbrowse mcp` (Parity-compatible).
    #[arg(long, hide = true)]
    browser_mcp: bool,
    /// Chrome native-messaging host entry point (installed by scripts/install-browser-host.sh).
    #[arg(long, hide = true)]
    chrome_native_host: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the browser MCP server over stdio (default when no subcommand is given).
    Mcp,
    /// Print the detected browser, profile, extension bridge and OCR status.
    Doctor,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli.chrome_native_host {
        return chrome_native::run_host();
    }
    if cli.browser_mcp {
        return browser::run_mcp_server().await;
    }
    match cli.command.unwrap_or(Command::Mcp) {
        Command::Mcp => browser::run_mcp_server().await,
        Command::Doctor => {
            doctor();
            Ok(())
        }
    }
}

fn doctor() {
    let dir = config::config_dir();
    println!("openbrowse {}", env!("CARGO_PKG_VERSION"));
    println!("config dir: {}", dir.display());
    println!("image engine: {}", browser::current_image_engine(&dir));
    match browser::chrome_path() {
        Ok(path) => println!("chrome: {}", path.display()),
        Err(error) => println!("chrome: not found ({error})"),
    }
    let sockets = chrome_native::socket_paths();
    println!(
        "extension bridge: {} socket(s) in {}",
        sockets.len(),
        chrome_native::bridge_dir().display()
    );
    for socket in sockets {
        println!("  {}", socket.display());
    }
    let ocr = ocr::OcrConfig::load();
    println!(
        "ocr: {} (helper: {})",
        if ocr.available() {
            "available"
        } else {
            "unavailable"
        },
        ocr.helper.display()
    );
    println!(
        "max image side: {}px ({} px cap)",
        image_fit::MAX_SIDE,
        image_fit::MAX_PIXELS
    );
}
