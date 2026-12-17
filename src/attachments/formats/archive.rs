use super::*;
use std::{collections::HashSet, io::SeekFrom};
fn safe(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 1024
            && !name.starts_with('/')
            && !name.contains(['\\', ':'])
            && !name.chars().any(char::is_control)
            && !name.split('/').any(|p| p == ".."),
        "Unsafe archive path"
    );
    Ok(())
}
fn member(o: &mut Out, name: &str, b: &[u8]) -> Result<()> {
    ensure!(
        !b.contains(&0),
        "Binary archive member; only UTF-8 text supported"
    );
    o.lines(
        json!({"member":name}),
        std::str::from_utf8(b).context("Member is not UTF-8 text")?,
    )
}
fn list(o: &mut Out, name: &str, size: u64) -> Result<()> {
    o.emit(json!({"member":name,"size":size}), name)
}

// Validate the same metadata the ZIP library will use before it reserves
// an index. A large payload offset is fine; a large index is not. Support
// the fixed ZIP64 v1 record, not split archives or extensible/encrypted CD.
fn directory(f: &mut File) -> Result<usize> {
    const TAIL: usize = 65535 + 22 + 20 + 56;
    let size = f.metadata()?.len();
    let start = size.saturating_sub(TAIL as u64);
    checkpoint()?;
    f.seek(SeekFrom::Start(start))?;
    let b = bounded(&mut *f, TAIL)?;
    let mut ends = b
        .windows(4)
        .enumerate()
        .filter(|(_, m)| *m == b"PK\x05\x06");
    let (i, _) = ends.next().context("Missing ZIP directory")?;
    ensure!(
        ends.next().is_none() && i + 22 <= b.len(),
        "Ambiguous or truncated ZIP directory"
    );
    let r = &b[i..];
    let u16_at = |off: usize| u16::from_le_bytes([r[off], r[off + 1]]) as u64;
    let u32_at =
        |off: usize| u32::from_le_bytes([r[off], r[off + 1], r[off + 2], r[off + 3]]) as u64;
    ensure!(
        r[4..8] == [0; 4] && r.len() == 22 + u16_at(20) as usize,
        "Split or malformed ZIP"
    );
    let (n, len, off, end) = if i >= 20 && &b[i - 20..i - 16] == b"PK\x06\x07" {
        ensure!(i >= 76, "Truncated ZIP64 directory");
        let loc = &b[i - 20..i];
        let z = &b[i - 76..i - 20];
        let end = start + (i - 76) as u64;
        ensure!(
            loc[4..8] == [0; 4]
                && loc[16..20] == 1u32.to_le_bytes()
                && loc[8..16] == end.to_le_bytes(),
            "Invalid or split ZIP64 locator"
        );
        ensure!(
            &z[..4] == b"PK\x06\x06" && z[4..12] == 44u64.to_le_bytes() && z[16..24] == [0; 8],
            "Unsupported ZIP64 end record"
        );
        let n = u64::from_le_bytes(z[32..40].try_into()?);
        let len = u64::from_le_bytes(z[40..48].try_into()?);
        let off = u64::from_le_bytes(z[48..56].try_into()?);
        let agrees = |a: u64, b: u64, sentinel: u64| a == sentinel || a == b;
        ensure!(
            z[24..32] == z[32..40]
                && agrees(u16_at(8), n, u16::MAX.into())
                && agrees(u16_at(10), n, u16::MAX.into())
                && agrees(u32_at(12), len, u32::MAX.into())
                && agrees(u32_at(16), off, u32::MAX.into()),
            "Conflicting ZIP64 directory fields"
        );
        (n, len, off, end)
    } else {
        ensure!(
            u16_at(8) == u16_at(10) && u32_at(16) != u32::MAX as u64,
            "Inconsistent ZIP entries or missing ZIP64 locator"
        );
        (u16_at(10), u32_at(12), u32_at(16), start + i as u64)
    };
    ensure!(
        n <= COUNT as u64
            && len <= 4 * M as u64
            && len >= n * 46
            && off.checked_add(len) == Some(end),
        "Invalid or excessive ZIP directory"
    );
    checkpoint()?;
    f.rewind()?;
    Ok(n as usize)
}
pub(super) struct Package<'a> {
    z: zip::ZipArchive<Source<'a>>,
    pub names: Vec<String>,
    left: usize,
    compressed: usize,
}
impl Package<'_> {
    pub fn has(&self, path: &str) -> bool {
        self.names.iter().any(|s| s == path)
    }
    pub fn get(&mut self, path: &str) -> Result<Vec<u8>> {
        checkpoint()?;
        safe(path)?;
        let r = self
            .z
            .by_name(path)
            .with_context(|| format!("Missing or unreadable package part: {path}"))?;
        let cap = self.left.min(PART).min(expanded(r.compressed_size()));
        let len = r.size();
        ensure!(
            r.is_file()
                && !r.encrypted()
                && r.compressed_size() <= self.compressed as u64
                && len <= cap as u64,
            "Unsupported or excessive ZIP member (size/ratio)"
        );
        self.compressed -= r.compressed_size() as usize;
        let b = bounded(r, cap)?;
        ensure!(len == b.len() as u64, "ZIP member length mismatch");
        self.left -= b.len();
        Ok(b)
    }
}
pub(super) fn zip(f: &mut File, k: &str, o: &mut Out) -> Result<()> {
    let count = directory(f)?;
    o.check()?;
    let config = zip::read::Config {
        archive_offset: zip::read::ArchiveOffset::Known(0),
    };
    let mut z = zip::ZipArchive::with_config(config, Source::new(f, o.start))?;
    o.check()?;
    ensure!(z.len() == count, "Duplicate ZIP names");
    let mut names = vec![];
    let mut seen = HashSet::new();
    for name in z.file_names() {
        o.check()?;
        let name = name?.into_owned();
        safe(&name)?;
        ensure!(seen.insert(name.clone()), "Duplicate ZIP name");
        names.push(name)
    }
    if k == "zip" && o.q.member.is_none() {
        for (i, name) in names.iter().enumerate() {
            o.check()?;
            let item = z.by_index_raw(i)?;
            ensure!(!item.is_symlink(), "ZIP links unsupported");
            list(o, name, item.size())?
        }
        return Ok(());
    }
    let mut p = Package {
        z,
        names,
        left: TOTAL,
        compressed: TOTAL,
    };
    if let Some(name) = o.q.member.as_deref() {
        return member(o, name, &p.get(name)?);
    }
    office::read(&mut p, k, o)
}
pub(super) fn tar(f: &mut File, k: &str, o: &mut Out) -> Result<()> {
    let mut compressed;
    let mut cap = TOTAL as u64;
    let size = f.metadata()?.len();
    let mut source = Source::new(f, o.start);
    let input: &mut dyn Read = if k == "tar" {
        &mut source
    } else {
        cap = expanded(size) as u64;
        compressed = flate2::read::MultiGzDecoder::new(source.take(TOTAL as u64));
        &mut compressed
    };
    tar_stream(input, cap, o)
}
pub(super) fn tar_stream(input: &mut dyn Read, cap: u64, o: &mut Out) -> Result<()> {
    // Raw mode prevents the library from allocating arbitrary extension
    // records or expanding sparse data. Parse only bounded name overrides.
    let mut ar = tar::Archive::new(input.take(cap + 1));
    let mut used = 0u64;
    let mut seen = HashSet::new();
    let mut selected = None;
    let mut next_name = None;
    let mut entries = ar.entries()?.raw(true).enumerate();
    loop {
        o.check()?;
        let Some((i, entry)) = entries.next() else {
            break;
        };
        o.check()?;
        ensure!(i < COUNT, "Excessive TAR entry count");
        let mut e = entry?;
        let ty = e.header().entry_type();
        let size = e.size();
        used = used
            .saturating_add(512)
            .saturating_add(size.saturating_add(511) / 512 * 512);
        ensure!(used < cap, "TAR scan budget exceeded");
        let name = String::from_utf8(e.path_bytes().into_owned())?;
        // POSIX extension headers may have no filename. They are never
        // exposed as members; both the override and data name are checked.
        if !name.is_empty() || !ty.is_pax_local_extensions() {
            safe(&name)?;
        }
        if ty.is_gnu_longname() {
            ensure!(next_name.is_none(), "Duplicate TAR name override");
            let bytes = bounded(e, 1025)?;
            let s = std::str::from_utf8(bytes.strip_suffix(&[0]).unwrap_or(&bytes))?;
            safe(s)?;
            next_name = Some(s.to_owned());
            continue;
        }
        if ty.is_pax_local_extensions() {
            ensure!(size <= 65536, "Excessive PAX headers");
            for attr in e.pax_extensions()?.context("Missing PAX fields")? {
                let attr = attr?;
                match attr.key()? {
                    "path" => {
                        let s = attr.value()?;
                        safe(s)?;
                        ensure!(
                            next_name.replace(s.to_owned()).is_none(),
                            "Duplicate TAR name override"
                        )
                    }
                    "mtime" | "atime" | "ctime" | "uid" | "gid" | "uname" | "gname" | "comment" => {
                    }
                    _ => bail!("Unsupported PAX extension"),
                }
            }
            continue;
        }
        ensure!(
            ty.is_file() || ty.is_dir(),
            "TAR links and special records unsupported"
        );
        let name = next_name.take().unwrap_or(name);
        ensure!(seen.insert(name.clone()), "Duplicate TAR entries");
        if let Some(want) = o.q.member.as_deref() {
            if name == want {
                ensure!(
                    ty.is_file() && size <= PART as u64,
                    "Invalid or excessive TAR member"
                );
                let b = bounded(e, PART)?;
                ensure!(b.len() as u64 == size, "Truncated TAR member");
                selected = Some(b)
            }
        } else {
            list(o, &name, size)?
        }
    }
    ensure!(
        !seen.is_empty() && next_name.is_none(),
        "Empty or invalid TAR archive"
    );
    // Consume the bounded trailer to verify gzip CRCs. No expanded copy.
    let mut remaining = ar.into_inner();
    let mut chunk = vec![0; 32768];
    loop {
        o.check()?;
        if remaining.read(&mut chunk)? == 0 {
            break;
        }
    }
    o.check()?;
    ensure!(remaining.limit() > 0, "TAR expansion budget exceeded");
    if let Some(name) = o.q.member.as_deref() {
        member(o, name, &selected.context("Missing TAR member")?)?
    }
    Ok(())
}
pub(super) fn seven(f: &mut File, o: &mut Out) -> Result<()> {
    let mut reader = sevenz_rust2::ArchiveReader::new_with_memory_limit(
        Source::new(f, o.start),
        Default::default(),
        32768,
    )?;
    o.check()?;
    reader.set_thread_count(1);
    let a = reader.archive();
    ensure!(a.files.len() <= COUNT, "Excessive 7z directory");
    let mut seen = HashSet::new();

    let mut found = false;
    for (i, item) in a.files.iter().enumerate() {
        o.check()?;
        safe(&item.name)?;
        ensure!(
            seen.insert(&item.name)
                && !item.is_anti_item
                && item.windows_attributes & 0x400 == 0
                && (item.windows_attributes >> 16) & 0xf000 != 0xa000,
            "Duplicate or unsafe 7z member"
        );

        if let Some(name) = o.q.member.as_deref() {
            if item.name == name {
                ensure!(
                    !item.is_directory && !a.is_file_encrypted(i) && item.size <= PART as u64,
                    "Invalid, encrypted or excessive 7z member"
                );
                if let Some(block) = a.stream_map.file_block_index[i] {
                    let indices = a.stream_map.block_first_pack_stream_index();
                    let start = indices[block];
                    let end = indices
                        .get(block + 1)
                        .copied()
                        .unwrap_or(a.pack_sizes().len());
                    let packed = a
                        .pack_sizes()
                        .get(start..end)
                        .context("Invalid 7z block map")?
                        .iter()
                        .copied()
                        .fold(0u64, u64::saturating_add);
                    ensure!(
                        packed <= TOTAL as u64
                            && a.blocks[block].get_unpack_size() <= expanded(packed) as u64,
                        "Excessive 7z block expansion"
                    )
                }
                found = true
            }
        } else {
            list(o, &item.name, item.size)?
        }
    }
    if let Some(name) = o.q.member.as_deref() {
        ensure!(found, "Missing member or excessive 7z expansion");
        o.check()?;
        let bytes = reader.read_file(name)?;
        o.check()?;
        member(o, name, &bytes)?
    }
    Ok(())
}
