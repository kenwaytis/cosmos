//! Standalone, std-only Pi RPC fixture compiled into the isolated test directory.
use std::io::{self, BufRead, Write};
use std::net::TcpStream;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("1.0.0");
        return;
    }
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        if line.contains(r#""type":"get_available_models""#) {
            println!(
                "{}",
                r#"{"id":"models","data":{"models":[{"provider":"test","id":"demo"}]}}"#
            );
        } else if line.contains(r#""type":"get_state""#) {
            println!("{}", r#"{"id":"state","data":{}}"#);
        } else if line.contains(r#""type":"prompt""#) {
            let port: u16 = std::env::var("ATTACHMENT_TEST_PORT")
                .unwrap()
                .parse()
                .unwrap();
            TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
                .unwrap()
                .write_all(line.as_bytes())
                .unwrap();
            println!(
                "{}",
                r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"mock complete"}]}}"#
            );
            println!("{}", r#"{"type":"agent_end"}"#);
        }
    }
}
