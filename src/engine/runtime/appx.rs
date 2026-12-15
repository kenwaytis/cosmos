//! Only resolve current-user registrations, never enumerate protected WindowsApps folders.
use std::path::{Path, PathBuf};
const FAMILIES: [&str; 2] = [
    "OpenAI.Codex_2p2nqsd0c76g0",
    "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0",
];
fn rank(full: &str, arch: &str) -> Option<([u16; 4], bool)> {
    let mut fields = full.split('_');
    let name = fields.next()?;
    let version = fields
        .next()?
        .split('.')
        .map(str::parse)
        .collect::<Result<Vec<u16>, _>>()
        .ok()?
        .try_into()
        .ok()?;
    let cpu = fields.next()?;
    if !matches!(cpu, "arm64" | "x64" | "x86" | "neutral") || !fields.next()?.is_empty() {
        return None;
    }
    let family = format!("{name}_{}", fields.next()?);
    (fields.next().is_none() && FAMILIES.contains(&family.as_str()))
        .then_some((version, cpu == arch))
}
fn layouts(root: &Path) -> [PathBuf; 2] {
    let r = root.join("app").join("resources");
    [
        r.join("codex.exe"),
        r.join("codex-cli").join("bin").join("codex.exe"),
    ]
}
#[cfg(windows)]
pub(super) fn candidates() -> Vec<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
        Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
    };
    let mut roots = vec![];
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    for family in FAMILIES {
        let wide: Vec<u16> = family.encode_utf16().chain([0]).collect();
        let (mut count, mut length) = (0, 0);
        // SAFETY: each API first reports the required buffer sizes. Both output buffers
        // live until all strings are copied; discard a raced package update on error.
        unsafe {
            if GetPackagesByPackageFamily(
                wide.as_ptr(),
                &mut count,
                null_mut(),
                &mut length,
                null_mut(),
            ) != ERROR_INSUFFICIENT_BUFFER
            {
                continue;
            }
            let mut names = vec![null_mut(); count as usize];
            let mut buf = vec![0u16; length as usize];
            if GetPackagesByPackageFamily(
                wide.as_ptr(),
                &mut count,
                names.as_mut_ptr(),
                &mut length,
                buf.as_mut_ptr(),
            ) != ERROR_SUCCESS
            {
                continue;
            }
            for ptr in names.into_iter().take(count as usize) {
                let offset = (ptr as usize).wrapping_sub(buf.as_ptr() as usize) / 2;
                let Some(tail) = buf.get(offset..) else {
                    continue;
                };
                let Some(end) = tail.iter().position(|&x| x == 0) else {
                    continue;
                };
                let Some(key) = rank(&String::from_utf16_lossy(&tail[..end]), arch) else {
                    continue;
                };
                let mut len = 0;
                if GetPackagePathByFullName(ptr, &mut len, null_mut()) != ERROR_INSUFFICIENT_BUFFER
                    || len == 0
                {
                    continue;
                }
                let mut path = vec![0u16; len as usize];
                if GetPackagePathByFullName(ptr, &mut len, path.as_mut_ptr()) == ERROR_SUCCESS
                    && len > 1
                {
                    let root = PathBuf::from(OsString::from_wide(&path[..len as usize - 1]));
                    if root.is_absolute() {
                        roots.push((key, root));
                    }
                }
            }
        }
    }
    roots.sort_by_key(|(k, _)| std::cmp::Reverse(*k));
    roots
        .into_iter()
        .flat_map(|(_, root)| layouts(&root))
        .collect()
}
#[test]
fn validates_family_version_arch_and_cli_layouts() {
    let old = rank("OpenAI.Codex_26.9.1.0_x64__2p2nqsd0c76g0", "x64").unwrap();
    let new = rank(
        "OpenAI.ChatGPT-Desktop_26.10.1.0_arm64__2p2nqsd0c76g0",
        "x64",
    )
    .unwrap();
    assert!(new > old);
    assert!(old.1 && !new.1);
    assert_eq!(rank("OpenAI.Codex_26.9.1.0_x64__other", "x64"), None);
    assert_eq!(
        rank("OpenAI.Codex_26.9.1.0_x64__2p2nqsd0c76g0_extra", "x64"),
        None
    );
    let paths = layouts(Path::new("root"));
    assert!(paths[0].ends_with("app/resources/codex.exe"));
    assert!(paths[1].ends_with("app/resources/codex-cli/bin/codex.exe"));
}
