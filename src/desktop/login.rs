//! Browser on the desktop, verifier and exchange on the selected host.
use anyhow::{Context, Result, ensure};
use cosmos_agent::{Host, Request, i18n::tr, transport::Client};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::{Duration, timeout},
};

pub enum Event<T = ()> {
    Browser(String),
    Finished(Result<T>),
}
pub fn start(host: Host, account: String) -> async_channel::Receiver<Event> {
    worker(move |tx| async move { authorize(host, Some(account), &tx).await })
}
fn quota_request(op: &str, value: String) -> Request {
    Request::Provider {
        action: format!("quota.{op}"),
        value,
    }
}
pub fn quota(
    host: Host,
    op: &'static str,
) -> async_channel::Receiver<Event<cosmos_agent::quota::View>> {
    worker(move |tx| async move {
        let op = if op == "login" {
            authorize(host.clone(), None, &tx).await?;
            "open"
        } else {
            op
        };
        let reply = Client::connect(&host)
            .await?
            .call(quota_request(op, String::new()))
            .await?;
        Ok(serde_json::from_str(&reply.text)?)
    })
}
fn worker<T: Send + 'static, F: Future<Output = Result<T>>>(
    run: impl FnOnce(async_channel::Sender<Event<T>>) -> F + Send + 'static,
) -> async_channel::Receiver<Event<T>> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)
            .and_then(|rt| rt.block_on(run(tx.clone())));
        let _ = tx.send_blocking(Event::Finished(result));
    });
    rx
}
async fn authorize<T>(
    host: Host,
    account: Option<String>,
    tx: &async_channel::Sender<Event<T>>,
) -> Result<()> {
    // The desktop owns the receiver. Dropping its task releases the callback
    // listener instead of making a retry wait for the browser timeout.
    tokio::select! {
        biased;
        _ = tx.closed() => anyhow::bail!("cancelled"),
        result = browser_flow(host, account, tx) => result,
    }
}
async fn browser_flow<T>(
    host: Host,
    account: Option<String>,
    tx: &async_channel::Sender<Event<T>>,
) -> Result<()> {
    let quota = account.is_none();
    let listener =
        TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, if quota { 1455 } else { 0 })).await?;
    let port = listener.local_addr()?.port();
    let mut client = Client::connect(&host).await?;
    let (request, path, redirect) = match account {
        Some(account) => (
            Request::Login { port, account },
            "/api/accounts/authorize",
            format!("http://127.0.0.1:{port}/auth/callback"),
        ),
        None => (
            quota_request("login", String::new()),
            "/oauth/authorize",
            cosmos_agent::quota::REDIRECT.into(),
        ),
    };
    let url = client.call(request).await?.text;
    let u = reqwest::Url::parse(&url)?;
    ensure!(
        u.origin().ascii_serialization() == "https://auth.openai.com" && u.path() == path,
        "Invalid authorization URL"
    );
    let param = |key: &str| {
        u.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    ensure!(
        param("redirect_uri") == Some(redirect),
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
    let result = client
        .call(if quota {
            quota_request("callback", query)
        } else {
            Request::Callback { query }
        })
        .await;
    let msg = if result.is_ok() {
        tr("Signed in. Return to Cosmos.")
    } else {
        tr("Sign-in failed. Return to Cosmos.")
    };
    let _=socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{msg}").as_bytes()).await;
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{Event, Host, authorize};

    #[tokio::test]
    async fn closed_login_requests_cancel_before_host_or_browser_io() {
        for _ in 0..2 {
            let (tx, rx) = async_channel::unbounded::<Event>();
            drop(rx);
            let err = authorize(Host::default(), Some(String::new()), &tx)
                .await
                .unwrap_err();
            assert_eq!(err.to_string(), "cancelled");
        }
    }
}
