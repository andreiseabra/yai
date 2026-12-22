//! The only way out of an isolated command (`10-permissoes.md` §4): an HTTP
//! proxy outside the sandbox that opens HTTPS tunnels to the domains on a list.
//! It does not see inside them.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

/// Where packages come from. The Go proxy is left out: it fetches from any
/// domain, which would carry data out.
const REGISTRIES: &[&str] = &[
    "crates.io",
    "index.crates.io",
    "static.crates.io",
    "registry.npmjs.org",
    "registry.yarnpkg.com",
    "pypi.org",
    "files.pythonhosted.org",
];

/// Longest request head accepted.
const MAX_HEAD: u64 = 16 * 1024;
const CONNECT: Duration = Duration::from_secs(20);
/// A tunnel nothing goes through for this long is dropped.
const IDLE: Duration = Duration::from_secs(120);
/// Tunnels at once: a command must not use up the program's threads.
const MAX_OPEN: usize = 64;

/// The port of the process's proxy, started the first time it is asked for.
/// `YAI_ALLOW_DOMAINS` (comma separated) adds the user's own domains.
pub(crate) fn port() -> Option<u16> {
    static PORT: OnceLock<Option<u16>> = OnceLock::new();
    *PORT.get_or_init(|| {
        let extra = std::env::var("YAI_ALLOW_DOMAINS").unwrap_or_default();
        let allowed = REGISTRIES
            .iter()
            .copied()
            .chain(extra.split(',').map(str::trim).filter(|d| !d.is_empty()))
            .map(str::to_lowercase)
            .collect();
        start(allowed).ok()
    })
}

fn start(allowed: Vec<String>) -> std::io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let allowed = Arc::new(allowed);
    let open = Arc::new(AtomicUsize::new(0));
    thread::Builder::new()
        .name("yai-proxy".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // Out of descriptors, for instance: do not spin on it.
                    thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if open.fetch_add(1, Ordering::SeqCst) >= MAX_OPEN {
                    open.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let (allowed, count) = (allowed.clone(), open.clone());
                let spawned = thread::Builder::new().spawn(move || {
                    // A broken connection is the client's to report.
                    let _ = serve(stream, &allowed);
                    count.fetch_sub(1, Ordering::SeqCst);
                });
                if spawned.is_err() {
                    open.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })?;
    Ok(port)
}

/// Host and port a `CONNECT` asks for. Plain HTTP is not carried: its `Host`
/// header and what follows on the connection could name another site.
fn target(request_line: &str) -> Option<(String, u16)> {
    let mut words = request_line.split_whitespace();
    let (method, authority) = (words.next()?, words.next()?);
    // `user@host` would make the list be checked against the wrong name.
    if method != "CONNECT" || authority.contains('@') {
        return None;
    }
    let (host, port) = authority.rsplit_once(':')?;
    Some((
        host.trim_end_matches('.').to_lowercase(),
        port.parse().ok()?,
    ))
}

/// Whether an address is out on the internet, not this machine or its network.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_broadcast()
                || a == 0
                || (a == 100 && (64..128).contains(&b))
                || a >= 224)
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(mapped) => public(IpAddr::V4(mapped)),
            None => {
                !(ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_multicast()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local())
            }
        },
    }
}

fn refuse(mut client: TcpStream, status: &str, why: &str) -> std::io::Result<()> {
    write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{why}",
        why.len()
    )
}

fn serve(mut client: TcpStream, allowed: &[String]) -> std::io::Result<()> {
    client.set_read_timeout(Some(IDLE))?;
    client.set_write_timeout(Some(IDLE))?;
    let mut reader = BufReader::new(client.try_clone()?).take(MAX_HEAD);
    let mut head = String::new();
    loop {
        let start = head.len();
        if reader.read_line(&mut head)? == 0 {
            return Ok(());
        }
        if head[start..].trim().is_empty() {
            break;
        }
    }
    let Some((host, port)) = target(head.lines().next().unwrap_or_default()) else {
        return refuse(
            client,
            "400 Bad Request",
            "Yai: only HTTPS (CONNECT) is carried.\n",
        );
    };
    if !allowed.contains(&host) || port != 443 {
        let why = format!(
            "Yai: {host}:{port} is not on the list of allowed domains. Tell the user; they can \
             add it with YAI_ALLOW_DOMAINS.\n"
        );
        return refuse(client, "403 Forbidden", &why);
    }
    // A name on the list must not lead into this machine or its network.
    let addresses: Vec<SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()?
        .filter(|address| public(address.ip()))
        .collect();
    let mut server = addresses
        .iter()
        .find_map(|address| TcpStream::connect_timeout(address, CONNECT).ok())
        .ok_or(std::io::ErrorKind::NotConnected)?;
    server.set_read_timeout(Some(IDLE))?;
    server.set_write_timeout(Some(IDLE))?;
    client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    // What the client had already sent after the head.
    let mut client_side = reader.into_inner();
    server.write_all(client_side.buffer())?;
    client_side.consume(client_side.buffer().len());
    let mut upstream = server.try_clone()?;
    let up = thread::Builder::new().spawn(move || {
        let _ = std::io::copy(&mut client_side, &mut upstream);
        let _ = upstream.shutdown(Shutdown::Write);
    })?;
    let down = std::io::copy(&mut server, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = server.shutdown(Shutdown::Both);
    let _ = up.join();
    down.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("proxy");
        stream.write_all(request.as_bytes()).expect("send");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("answer");
        answer
    }

    #[test]
    fn only_listed_domains_and_web_ports_get_through() {
        let port = start(vec!["crates.io".into()]).expect("proxy");
        for refused in [
            "CONNECT example.com:443 HTTP/1.1",
            "CONNECT crates.io:22 HTTP/1.1",
            "CONNECT crates.io.example.com:443 HTTP/1.1",
        ] {
            let answer = ask(port, &format!("{refused}\r\n\r\n"));
            assert!(answer.starts_with("HTTP/1.1 403"), "{refused}: {answer}");
        }
        for wrong in [
            "CONNECT crates.io:443@example.com:443 HTTP/1.1",
            "GET http://crates.io/ HTTP/1.1",
        ] {
            let answer = ask(port, &format!("{wrong}\r\n\r\n"));
            assert!(answer.starts_with("HTTP/1.1 400"), "{wrong}: {answer}");
        }
    }

    #[test]
    fn a_request_line_gives_the_host_it_will_really_reach() {
        let tunnel = target("CONNECT Crates.IO.:443 HTTP/1.1").expect("tunnel");
        assert_eq!(tunnel, ("crates.io".into(), 443));
        assert!(target("GET http://pypi.org/simple HTTP/1.1").is_none());
    }

    #[test]
    fn only_internet_addresses_are_connected_to() {
        for inside in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!public(inside.parse().expect("address")), "{inside}");
        }
        assert!(public("1.1.1.1".parse().expect("address")));
        assert!(public("2606:4700::1111".parse().expect("address")));
    }
}
