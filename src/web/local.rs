use super::*;
use reqwest::Url;
use std::net::IpAddr;

fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => !matches!(
            v.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [168, 63, 129, 16]
        ),
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    v.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002, ..] | [0x3fff, 0..=0xfff, ..]
                )
        }
    }
}

async fn client(url: &Url) -> Result<reqwest::Client> {
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none(),
        "Local fetch requires a public HTTP(S) URL on its default port without credentials"
    );
    let host = url.host_str().context("Missing host")?;
    let name = host.trim_matches(['[', ']']).trim_end_matches('.');
    ensure!(
        name.parse::<IpAddr>().is_ok()
            || (name.contains('.')
                && ![".localhost", ".local", ".internal", ".home.arpa", ".onion"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))),
        "Local hostnames are not allowed"
    );
    // Pin this hop to the checked DNS answers. Never inherit a proxy or cookies.
    let addrs: Vec<_> =
        tokio::net::lookup_host((name, url.port_or_known_default().context("Missing port")?))
            .await?
            .collect();
    ensure!(
        !addrs.iter().any(|a| matches!(a.ip().to_canonical(), IpAddr::V4(v) if matches!(v.octets(), [198, 18 | 19, ..]))),
        "DNS returned a reserved address (198.18.0.0/15). Local fetch requires public DNS answers; check proxy Fake-IP settings."
    );
    ensure!(
        !addrs.is_empty() && addrs.iter().all(|a| public(a.ip())),
        "Local fetch requires a public address"
    );
    Ok(reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(host, &addrs)
        .user_agent(concat!("Cosmos/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

fn markdown(text: &str) -> Result<Value> {
    use htmd::options::{NestingDepthLimit, Options};
    let converter = htmd::HtmlToMarkdown::builder()
        .options(Options {
            nesting_depth_limit: NestingDepthLimit::Error(96),
            ..Default::default()
        })
        .skip_tags(vec![
            "head", "script", "style", "template", "svg", "iframe", "noscript",
        ])
        .build();
    let tree = converter.html_to_tree(text)?;
    let title = tree
        .root()
        .find(|n| n.tag_name() == Some("title"))
        .and_then(|n| n.first_child())
        .and_then(|n| n.text().map(|s| clip(s.trim(), 512)));
    let content = converter.convert(&tree)?;
    ensure!(
        !content.trim().is_empty(),
        "Page has no readable static content"
    );
    Ok(json!({"title":title,"content":content}))
}

pub(super) async fn fetch(args: &Value) -> Result<String> {
    let mut url = Url::parse(args["url"].as_str().context("Missing URL")?)?;
    for _ in 0..=5 {
        let mut res = client(&url)
            .await?
            .get(url.clone())
            .header(
                "Accept",
                "text/html, text/markdown, text/plain, application/xhtml+xml, application/json",
            )
            .send()
            .await?
            .error_for_status()?;
        if res.status().is_redirection() {
            url = url.join(
                res.headers()
                    .get("location")
                    .context("Missing redirect location")?
                    .to_str()?,
            )?;
            continue;
        }
        let mime = res
            .headers()
            .get("content-type")
            .context("Missing content type")?
            .to_str()?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let html = matches!(mime.as_str(), "text/html" | "application/xhtml+xml");
        ensure!(
            html || mime.starts_with("text/")
                || mime == "application/json"
                || mime.ends_with("+json"),
            "Unsupported page type: {mime}"
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 4 * 1024 * 1024,
                "Page exceeds 4 MiB"
            );
            bytes.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(bytes).context("Expected UTF-8 web content")?;
        let page = if html {
            tokio::task::spawn_blocking(move || markdown(&text)).await??
        } else {
            json!({"content":text})
        };
        let mut page_args = args.clone();
        page_args["url"] = json!(url.as_str());
        return render(false, &page_args, page);
    }
    anyhow::bail!("Too many redirects")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn blocks_private_targets() {
        for target in [
            "http://127.1",
            "https://198.18.0.20/",
            "http://[::ffff:10.0.0.1]",
            "http://169.254.169.254/",
            "http://[::1]",
            "http://192.168.1.1",
            "http://localhost",
            "http://user@example.org",
            "file:///tmp/x",
            "https://example.org:8080",
        ] {
            assert!(
                client(&Url::parse(target).unwrap()).await.is_err(),
                "{target}"
            );
        }
        assert!(public("1.1.1.1".parse().unwrap()));
        assert!(public("2606:4700:4700::1111".parse().unwrap()));
    }
    #[tokio::test]
    #[ignore = "requires public internet access"]
    async fn fetch_public_page() -> Result<()> {
        let page = fetch(&json!({"url":"https://example.org/"})).await?;
        assert!(page.contains("Example Domain"));
        Ok(())
    }
    #[test]
    fn converts_static_html() -> Result<()> {
        let page = markdown(
            "<title>中文 &amp; Test</title><h2>Hello</h2><script>hidden</script><p><a href='https://example.org/'>link</a></p>",
        )?;
        assert_eq!(page["title"], "中文 & Test");
        let text = page["content"].as_str().unwrap();
        assert!(
            text.contains("## Hello")
                && text.contains("[link](https://example.org/)")
                && !text.contains("hidden"),
            "{text}"
        );
        Ok(())
    }
}
