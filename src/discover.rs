use crate::state::Home;
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const PORT: u16 = 8789;

#[derive(Serialize)]
struct Beacon {
    useless: u8,
    name: String,
    url: String,
    card: String,
}

pub fn stub_path(home: &Home) -> std::path::PathBuf {
    home.root.join("discover.stub")
}

pub fn advertise(home: &Home, listen: &str) {
    if !crate::auth::listen_is_public(listen) {
        return;
    }
    let root = home.root.clone();
    let listen = listen.to_string();
    std::thread::spawn(move || {
        let home = Home::new(root);
        loop {
            let _ = send_beacon(&home, &listen);
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

pub fn scan(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot scan for peer devices".into());
    }
    if stub_path(home).exists() {
        let raw = std::fs::read_to_string(stub_path(home)).unwrap_or_default();
        let found: Vec<serde_json::Value> = raw
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let mut parts = line.split_whitespace();
                serde_json::json!({
                    "name": parts.next().unwrap_or("peer"),
                    "url": parts.next().unwrap_or(""),
                })
            })
            .collect();
        return serde_json::to_string_pretty(&found).map_err(|err| err.to_string());
    }
    let socket = UdpSocket::bind(("0.0.0.0", PORT)).map_err(|err| err.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_millis(400)))
        .map_err(|err| err.to_string())?;
    let started = Instant::now();
    let mut found = Vec::new();
    let mut buf = [0u8; 1024];
    while started.elapsed() < Duration::from_millis(1500) {
        match socket.recv_from(&mut buf) {
            Ok((len, _)) => {
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&buf[..len]) {
                    if value.get("useless").and_then(|item| item.as_u64()) == Some(1) {
                        found.push(value);
                    }
                }
            }
            Err(_) => {}
        }
    }
    serde_json::to_string_pretty(&found).map_err(|err| err.to_string())
}

fn send_beacon(home: &Home, listen: &str) -> Result<(), String> {
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|err| err.to_string())?;
    socket.set_broadcast(true).map_err(|err| err.to_string())?;
    let host = lan_ip().unwrap_or_else(|| "127.0.0.1".into());
    let port = listen
        .rsplit_once(':')
        .map(|(_, port)| port)
        .unwrap_or("8787");
    let url = format!("http://{host}:{port}");
    let name = hostname();
    let beacon = Beacon {
        useless: 1,
        name,
        card: format!("{url}/.well-known/agent-card.json"),
        url,
    };
    let payload = serde_json::to_vec(&beacon).map_err(|err| err.to_string())?;
    let dest = SocketAddr::from((Ipv4Addr::BROADCAST, PORT));
    socket
        .send_to(&payload, dest)
        .map_err(|err| err.to_string())?;
    let _ = home;
    Ok(())
}

fn lan_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip.to_string()),
        _ => None,
    }
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|value| value.trim().to_string())
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "useless-os".into())
}
