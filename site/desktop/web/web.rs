//! Stand-ins for what a page does not have.

/// Background jobs run at once, in place. They are all short here.
pub fn spawn<T>(f: impl FnOnce() -> T) {
    f();
}

pub fn sleep(_: std::time::Duration) {}

/// Unix file details the browser's file system does not keep.
pub trait MetaExt {
    fn mode(&self) -> u32;
    fn uid(&self) -> u32 {
        1000
    }
    fn dev(&self) -> u64 {
        1
    }
    fn ino(&self) -> u64 {
        0
    }
    fn mtime(&self) -> i64;
}
impl MetaExt for std::fs::Metadata {
    fn mode(&self) -> u32 {
        if self.is_dir() { 0o40755 } else { 0o100644 }
    }
    fn mtime(&self) -> i64 {
        self.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
    }
}
pub trait PermExt {
    fn mode(&self) -> u32;
}
impl PermExt for std::fs::Permissions {
    fn mode(&self) -> u32 {
        0o644
    }
}
pub trait OsStrExt {
    fn as_bytes(&self) -> &[u8];
}
impl OsStrExt for std::ffi::OsStr {
    fn as_bytes(&self) -> &[u8] {
        self.as_encoded_bytes()
    }
}
pub fn symlink(_: impl AsRef<std::path::Path>, _: impl AsRef<std::path::Path>) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
