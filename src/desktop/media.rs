use super::*;
use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use cosmos_agent::{ImageRef, transport::Client};
use std::{collections::VecDeque, sync::Arc, time::Duration};
use targets::{Target, parse};

// A slow SSH transfer must not occupy the session pump (including Stop).
// Serialize only image reads and reuse their connection across visible rows.
pub type Connection = Arc<tokio::sync::Mutex<Option<Client>>>;

#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    Host(usize, String, ImageRef),
    Web(reqwest::Url),
    #[cfg(target_os = "linux")]
    Preview(String, String),
    File(Box<Attachment>),
    Draft(usize, String, u64, usize),
}
impl Source {
    pub fn markdown(host: usize, id: &str, url: &str, personal_reply: bool) -> Option<Self> {
        #[cfg(not(target_os = "linux"))]
        let _ = personal_reply;
        match parse(url)? {
            Target::Web(url) => Some(Self::Web(url)),
            #[cfg(target_os = "linux")]
            Target::Path(path) if host == 0 && personal_reply && artifact(&path).is_some() => {
                Some(Self::Preview(id.into(), path))
            }
            Target::Path(path) => Some(Self::Host(host, id.into(), ImageRef::Workspace(path))),
        }
    }
    async fn bytes(
        self,
        host: Host,
        connection: Connection,
        local: Option<String>,
    ) -> Result<Vec<u8>> {
        let data = match self {
            Self::File(a) => return tokio::task::spawn_blocking(move || a.preview_bytes()).await?,
            Self::Draft(..) => local.context("Missing image")?,
            Self::Web(url) => return download(url).await,
            #[cfg(target_os = "linux")]
            Self::Preview(_, path) => {
                return tokio::task::spawn_blocking(move || preview(&path)).await?;
            }
            Self::Host(_, id, source) => {
                let mut slot = connection.lock().await;
                // Only return the client after reading a complete reply. Cancellation
                // or timeout must not leave a stale response for the next image.
                let mut client = match slot.take() {
                    Some(c) => c,
                    None => Client::connect(&host).await?,
                };
                let response = client.call(Request::Image { id, source }).await;
                if response.is_ok()
                    || response
                        .as_ref()
                        .is_err_and(|e| e.is::<cosmos_agent::transport::Rejected>())
                {
                    *slot = Some(client);
                }
                drop(slot);
                response?.text
            }
        };
        let (_, s) = data.split_once(";base64,").context("Missing image")?;
        Ok(base64::engine::general_purpose::STANDARD.decode(s)?)
    }
}

// Display only: no Host request, journal attachment or model input. Limit
// automatic previews to a single file in a private Cosmos scratch directory.
#[cfg(target_os = "linux")]
fn artifact(path: &str) -> Option<(&str, &str)> {
    let (dir, name) = path.strip_prefix("/tmp/")?.split_once('/')?;
    if !(dir.starts_with("csm-") || dir.starts_with("cosmos-"))
        || name.contains('/')
        || name.starts_with('.')
    {
        return None;
    }
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif").then_some((dir, name))
}

#[cfg(target_os = "linux")]
fn preview(path: &str) -> Result<Vec<u8>> {
    use std::{
        fs::OpenOptions,
        io::Read,
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
    };
    let (dir, name) = artifact(path).context("Not a scratch image")?;
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(format!("/tmp/{dir}"))?;
    // SAFETY: geteuid takes no arguments and has no preconditions.
    let uid = unsafe { libc::geteuid() };
    let meta = dir.metadata()?;
    ensure!(
        meta.uid() == uid && meta.mode() & 0o077 == 0,
        "Not a private directory"
    );
    // Resolve relative to the checked directory descriptor even if renamed.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(format!("/proc/self/fd/{}/{name}", dir.as_raw_fd()))?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.uid() == uid && meta.nlink() == 1 && meta.mode() & 0o022 == 0,
        "Not a private artifact"
    );
    const LIMIT: u64 = 8 * 1024 * 1024;
    ensure!(meta.len() <= LIMIT, "Oversized image");
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "Oversized image");
    // Same magic, dimensions and decode checks as all other thumbnails.
    Ok(bytes)
}

// Automatic requests must not reach loopback, LAN or link-local services. Pin
// the validated DNS result and re-check redirects, with no ambient credentials.
fn public(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_multicast()
                && v.octets()[0] != 0
                && v.octets()[0] < 240
                && !(v.octets()[0] == 100 && (64..128).contains(&v.octets()[1]))
        }
        std::net::IpAddr::V6(v) => v.segments()[0] & 0xe000 == 0x2000,
    }
}
async fn download(mut url: reqwest::Url) -> Result<Vec<u8>> {
    for _ in 0..5 {
        let host = url.host_str().context("No host")?;
        let addrs: Vec<_> = tokio::net::lookup_host((
            host.trim_matches(['[', ']']),
            url.port_or_known_default().context("Bad port")?,
        ))
        .await?
        .filter(|a| public(a.ip()))
        .collect();
        ensure!(!addrs.is_empty(), "Not a public address");
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(host, &addrs)
            .build()?;
        let mut r = client.get(url.clone()).send().await?;
        if r.status().is_redirection() {
            let next = url.join(
                r.headers()
                    .get("location")
                    .context("No location")?
                    .to_str()?,
            )?;
            ensure!(
                matches!(parse(next.as_str()), Some(Target::Web(_))),
                "Invalid redirect"
            );
            url = next;
            continue;
        }
        r.error_for_status_ref()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024,
                "Image exceeds 8 MiB"
            );
            bytes.extend_from_slice(&chunk);
        }
        return Ok(bytes);
    }
    anyhow::bail!("Too many redirects")
}

type Picture = Arc<RenderImage>;
fn decode(bytes: &[u8], large: bool) -> Result<Picture> {
    use image::{ImageFormat::*, ImageReader};
    let reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    ensure!(
        matches!(reader.format(), Some(Png | Jpeg | Gif | WebP)),
        "Unsupported image"
    );
    let (w, h) = reader.into_dimensions()?;
    ensure!(
        w as u64 * h as u64 <= 24_000_000 && w.max(h) <= 16384,
        "Oversized image"
    );
    let image = image::load_from_memory(bytes)?;
    let (mw, mh) = if large { (2048, 2048) } else { (720, 360) };
    let mut rgba = if w > mw || h > mh {
        image.thumbnail(mw, mh)
    } else {
        image
    }
    .into_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(rgba)])))
}

struct Loaded {
    thumb: Picture,
    bytes: Arc<Vec<u8>>,
}
#[derive(Default)]
pub struct Media {
    pending: Vec<Source>,
    cache: VecDeque<(Source, Option<Loaded>)>,
    pub zoom: Option<Picture>,
}
impl Media {
    pub fn retry_failed(&mut self) {
        self.cache.retain(|(_, value)| value.is_some());
    }
}
impl Desk {
    pub fn picture(source: Option<Source>, desk: WeakEntity<Self>) -> ImageSource {
        ImageSource::Custom(Arc::new(move |_, cx| {
            let Some(src) = source.as_ref() else {
                return Some(Err(ImageCacheError::Other(Arc::new(anyhow::anyhow!(
                    "Invalid image"
                )))));
            };
            desk.update(cx, |d, cx| d.thumbnail(src, cx)).ok().flatten()
        }))
    }
    fn thumbnail(
        &mut self,
        src: &Source,
        cx: &mut Context<Self>,
    ) -> Option<Result<Picture, ImageCacheError>> {
        if let Some(i) = self.media.cache.iter().position(|(k, _)| k == src) {
            let entry = self.media.cache.remove(i).unwrap();
            let result =
                entry.1.as_ref().map(|x| x.thumb.clone()).ok_or_else(|| {
                    ImageCacheError::Other(Arc::new(anyhow::anyhow!("Invalid image")))
                });
            self.media.cache.push_back(entry);
            return Some(result);
        }
        if self.media.pending.contains(src) || self.media.pending.len() >= 3 {
            return None;
        }
        let src = src.clone();
        let mut local = None;
        let n = match &src {
            Source::Draft(n, id, revision, index) => {
                if *n != self.host || *id != self.id || *revision != self.attachments.revision {
                    return None;
                }
                local = Some(self.attached().get(*index)?.clone());
                *n
            }
            Source::Host(n, ..) if !self.machines[*n].online => return None,
            Source::Host(n, ..) => *n,
            Source::File(_) | Source::Web(_) => self.host,
            #[cfg(target_os = "linux")]
            Source::Preview(..) => 0,
        };
        let connection = self.machines[n].image_connection.clone();
        let host = self.hosts[n].clone();
        self.media.pending.push(src.clone());
        let fetch = src.clone();
        let task = self.pool.runtime.spawn(async move {
            let bytes = tokio::time::timeout(
                Duration::from_secs(20),
                fetch.bytes(host, connection, local),
            )
            .await??;
            tokio::task::spawn_blocking(move || {
                Ok::<_, anyhow::Error>(Loaded {
                    thumb: decode(&bytes, false)?,
                    bytes: Arc::new(bytes),
                })
            })
            .await?
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.ok().and_then(Result::ok);
            let _ = this.update(cx, |d, cx| {
                let m = &mut d.media;
                m.pending.retain(|s| s != &src);
                m.cache.push_back((src, result));
                while m.cache.len() > 96
                    || m.cache
                        .iter()
                        .filter_map(|(_, v)| v.as_ref())
                        .map(|x| x.bytes.len() + x.thumb.as_bytes(0).unwrap().len())
                        .sum::<usize>()
                        > 96 * 1024 * 1024
                {
                    if let Some((_, Some(old))) = m.cache.pop_front() {
                        cx.drop_image(old.thumb, None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        None
    }
    pub fn zoom(&mut self, src: &Source, cx: &mut Context<Self>) {
        let Some((_, Some(item))) = self.media.cache.iter().find(|(k, _)| k == src) else {
            return;
        };
        let bytes = item.bytes.clone();
        let thumb = item.thumb.clone();
        self.media.zoom = Some(thumb.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let Ok(full) = cx
                .background_executor()
                .spawn(async move { decode(&bytes, true) })
                .await
            else {
                return;
            };
            let _ = this.update(cx, |d, cx| {
                if d.media
                    .zoom
                    .as_ref()
                    .is_some_and(|z| Arc::ptr_eq(z, &thumb))
                {
                    d.media.zoom = Some(full);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub fn close_zoom(&mut self, cx: &mut Context<Self>) {
        if let Some(image) = self.media.zoom.take() {
            cx.drop_image(image, None);
            cx.notify();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{decode, public};
    #[cfg(target_os = "linux")]
    #[test]
    fn private_artifacts_are_local_personal_reply_only() -> anyhow::Result<()> {
        use super::{Source, preview};
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };
        let dir = tempfile::Builder::new().prefix("csm-").tempdir_in("/tmp")?;
        let file = dir.path().join("example.png");
        let path = file.to_str().unwrap();
        fs::write(&file, include_bytes!("../../docs/themes/appearance.png"))?;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
        assert!(decode(&preview(path)?, false).is_ok());
        for (host, reply, allowed) in [(0, true, true), (0, false, false), (1, true, false)] {
            assert_eq!(
                matches!(
                    Source::markdown(host, "pa", path, reply),
                    Some(Source::Preview(..))
                ),
                allowed
            );
        }
        for bad in [
            "/etc/image.png",
            "/tmp/csm-x/../x.png",
            "/tmp/csm-x/key.txt",
            "/tmp/x.png",
        ] {
            assert!(preview(bad).is_err());
        }
        let link = dir.path().join("other.png");
        symlink(&file, &link)?;
        assert!(preview(link.to_str().unwrap()).is_err());
        fs::remove_file(&link)?;
        fs::hard_link(&file, &link)?;
        assert!(preview(path).is_err());
        fs::remove_file(&link)?;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
        assert!(preview(path).is_err());
        Ok(())
    }

    #[test]
    fn preview_is_bounded_and_preserves_ratio() {
        let bytes = include_bytes!("../../docs/themes/appearance.png");
        let small = decode(bytes, false).unwrap().size(0);
        let large = decode(bytes, true).unwrap().size(0);
        assert!(small.height.0 <= 360 && small.width.0 <= 720);
        assert!(large.width > small.width);
        assert!(
            (small.width.0 as f32 / small.height.0 as f32
                - large.width.0 as f32 / large.height.0 as f32)
                .abs()
                < 0.01
        );
        assert!(decode(b"not an image", false).is_err());
    }
    #[test]
    fn automatic_downloads_exclude_internal_addresses() {
        for addr in [
            "127.0.0.1",
            "::1",
            "::ffff:10.0.0.1",
            "169.254.169.254",
            "192.168.0.1",
            "fc00::1",
            "100.64.0.1",
        ] {
            assert!(!public(addr.parse().unwrap()));
        }
        assert!(public("1.1.1.1".parse().unwrap()));
    }
}
