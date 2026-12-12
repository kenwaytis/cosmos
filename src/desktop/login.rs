//! Browser on the desktop, verifier and exchange on the selected host.
use anyhow::{Context, Result, ensure};
use cosmos_agent::{Host, Request, i18n::tr, transport::Client};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::{Duration, timeout},
};

pub enum Event {
    Browser(String),
    Finished(Result<()>),
}
pub fn start(host: Host, account: String) -> async_channel::Receiver<Event> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)
            .and_then(|rt| rt.block_on(authorize(host, account, &tx)));
        let _ = tx.send_blocking(Event::Finished(result));
    });
    rx
}
async fn authorize(host: Host, account: String, tx: &async_channel::Sender<Event>) -> Result<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let mut client = Client::connect(&host).await?;
    let url = client.call(Request::Login { port, account }).await?.text;
    let u = reqwest::Url::parse(&url)?;
    ensure!(
        u.origin().ascii_serialization() == "https://auth.openai.com"
            && u.path() == "/api/accounts/authorize",
        "Invalid authorization URL"
    );
    let param = |key: &str| {
        u.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    ensure!(
        param("redirect_uri") == Some(format!("http://127.0.0.1:{port}/auth/callback")),
        "Invalid callback URL"
    );
    let state = param("state").context("Missing OAuth state")?;
    tx.send(Event::Browser(url))
        .await
        .map_err(|_| anyhow::anyhow!("cancelled"))?;
    let (mut socket, query) = timeout(Duration::from_secs(600), async {
        loop {
            let (mut socket, _) = listener.accept().await?;
            let mut line = String::new();
            if !matches!(
                timeout(
                    Duration::from_secs(3),
                    BufReader::new((&mut socket).take(16384)).read_line(&mut line)
                )
                .await,
                Ok(Ok(_))
            ) {
                continue;
            }
            if let Some(path) = line
                .strip_prefix("GET /auth/callback?")
                .and_then(|line| line.split_whitespace().next())
            {
                let mut callback = reqwest::Url::parse("http://127.0.0.1/")?;
                callback.set_query(Some(path));
                if callback
                    .query_pairs()
                    .any(|(k, v)| k == "state" && v == state)
                {
                    break Ok::<_, anyhow::Error>((socket, path.to_owned()));
                }
            }
            let _ = socket
                .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                .await;
        }
    })
    .await
    .context("Login expired")??;
    let result = client.call(Request::Callback { query }).await;
    let msg = if result.is_ok() {
        tr("Signed in. Return to Cosmos.")
    } else {
        tr("Sign-in failed. Return to Cosmos.")
    };
    let _=socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{msg}").as_bytes()).await;
    result.map(|_| ())
}
