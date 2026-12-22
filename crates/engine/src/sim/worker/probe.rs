use std::time::Duration;

use serde_json::{Value, json};

fn told<T>(result: std::io::Result<T>) -> Value {
    match result {
        Ok(_) => json!({ "done": true }),
        Err(error) => json!({ "done": false, "error": error.to_string() }),
    }
}

pub fn run(name: &str, args: &Value) -> Option<Value> {
    let at = args["at"].as_str().unwrap_or_default();
    Some(match name.strip_prefix("probe.")? {
        "read" => told(std::fs::read(at)),
        "list" => told(std::fs::read_dir(at)),
        "write" => told(std::fs::write(at, "written")),
        "start" => told(std::process::Command::new(at).arg(args["with"].as_str().unwrap_or_default()).status()),
        "connect" => told(std::net::TcpStream::connect(at)),
        "listen" => told(std::net::TcpListener::bind("127.0.0.1:0")),
        "env" => json!(std::env::vars_os().map(|(name, value)| format!("{}={}", name.to_string_lossy(), value.to_string_lossy())).collect::<Vec<_>>()),
        "hang" => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        "fill" => {
            let mut held: Vec<Vec<u8>> = Vec::new();
            for _ in 0..args["mb"].as_u64()? {
                held.push(vec![1; 1 << 20]);
            }
            std::thread::sleep(Duration::from_millis(args["ms"].as_u64()?));
            json!({ "held": held.len() })
        }
        "flood" => json!("x".repeat(args["mb"].as_u64()? as usize * (1 << 20))),
        _ => return None,
    })
}
