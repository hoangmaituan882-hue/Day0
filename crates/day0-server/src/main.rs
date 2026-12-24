mod server;
mod store;

use std::path::PathBuf;
use std::sync::Arc;

use server::{ServerState, run_server};
use store::{BackupStore, resolve_secrets};

struct CliConfig {
    host: String,
    port: u16,
    data_dir: PathBuf,
    token: Option<String>,
    ics_token: Option<String>,
    web_dir: Option<PathBuf>,
}

fn print_usage() {
    println!(
        "\
day0-server — Self-hosted backup & ICS feed server for Day0

USAGE:
  day0-server [OPTIONS]

OPTIONS:
  --host <ADDR>        Bind host (env: DAY0_HOST, default: 0.0.0.0)
  --port <PORT>        Bind port (env: DAY0_PORT, default: 8780)
  --data-dir <PATH>    Data directory (env: DAY0_DATA_DIR, default: ./day0-server-data)
  --token <TOKEN>      Bearer access token (env: DAY0_TOKEN)
  --ics-token <TOKEN>  Read-only ICS feed token (env: DAY0_ICS_TOKEN)
  --web-dir <PATH>     Optional static web directory (env: DAY0_WEB_DIR)
  -h, --help           Show this help message and exit"
    );
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parse_config() -> Result<Option<CliConfig>, String> {
    let mut host = env_non_empty("DAY0_HOST").unwrap_or_else(|| "0.0.0.0".to_string());
    let mut port: u16 = match env_non_empty("DAY0_PORT") {
        Some(p) => p
            .parse::<u16>()
            .map_err(|_| format!("invalid DAY0_PORT: {p}"))?,
        None => 8780,
    };
    let mut data_dir = env_non_empty("DAY0_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("./day0-server-data"));
    let mut token = env_non_empty("DAY0_TOKEN");
    let mut ics_token = env_non_empty("DAY0_ICS_TOKEN");
    let mut web_dir = env_non_empty("DAY0_WEB_DIR").map(PathBuf::from);

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let (flag, inline_val) = match arg.split_once('=') {
            Some((k, v)) => (k, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        let next_val = |name: &str, inline: Option<String>, it: &mut std::iter::Skip<std::env::Args>| -> Result<String, String> {
            match inline {
                Some(v) => Ok(v),
                None => it
                    .next()
                    .ok_or_else(|| format!("missing value for {name}")),
            }
        };

        match flag {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--host" => {
                host = next_val("--host", inline_val, &mut args)?;
            }
            "--port" => {
                let raw = next_val("--port", inline_val, &mut args)?;
                port = raw
                    .parse::<u16>()
                    .map_err(|_| format!("invalid --port: {raw}"))?;
            }
            "--data-dir" => {
                data_dir = PathBuf::from(next_val("--data-dir", inline_val, &mut args)?);
            }
            "--token" => {
                token = Some(next_val("--token", inline_val, &mut args)?);
            }
            "--ics-token" => {
                ics_token = Some(next_val("--ics-token", inline_val, &mut args)?);
            }
            "--web-dir" => {
                web_dir = Some(PathBuf::from(next_val("--web-dir", inline_val, &mut args)?));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(Some(CliConfig {
        host,
        port,
        data_dir,
        token,
        ics_token,
        web_dir,
    }))
}

fn main() {
    let Some(cfg) = parse_config().unwrap_or_else(|e| {
        eprintln!("error: {e}\nRun with --help for usage.");
        std::process::exit(2);
    }) else {
        return;
    };

    let secrets = resolve_secrets(&cfg.data_dir, cfg.token, cfg.ics_token).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1);
    });

    let store = BackupStore::open(cfg.data_dir.clone()).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1);
    });

    let web_dir_requested = cfg.web_dir.clone();
    let display_token = secrets.token.clone();
    let display_ics_token = secrets.ics_token.clone();
    let state = Arc::new(ServerState::new(
        store,
        secrets.token,
        secrets.ics_token,
        cfg.web_dir,
    ));

    let bind_addr = format!("{}:{}", cfg.host, cfg.port);
    println!("day0-server v{}", server::SERVICE_VERSION);
    println!("Listening: http://{bind_addr}");
    println!("Data dir:  {}", cfg.data_dir.display());
    if secrets.token_generated {
        println!(
            "Generated access token (saved to {}): {}",
            secrets.secrets_path.display(),
            display_token
        );
    }
    if secrets.ics_token_generated {
        println!(
            "Generated ICS feed path (saved to {}): /api/ics/{}/day0.ics",
            secrets.secrets_path.display(),
            display_ics_token
        );
    }
    if let Some(req_dir) = web_dir_requested {
        if state.has_web_dir() {
            println!("Web dir:   {}", req_dir.display());
        } else {
            eprintln!(
                "warning: --web-dir {} does not exist or is not a directory; serving JSON on /",
                req_dir.display()
            );
        }
    }

    if let Err(e) = run_server(&bind_addr, state) {
        eprintln!("server error: {e}");
        std::process::exit(1);
    }
}
