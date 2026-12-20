//! Folder hashes kept between checks (#166), so a check reads an addon's files only when they
//! changed. Holds hashes of the user's own files, never source API data (ADR-0010).

/// What a folder looks like from `stat` alone: cheap to read, and it changes whenever a file
/// inside is added, removed, renamed or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderSignature {
    /// Regular files, counted the way hashing walks the folder.
    pub file_count: u64,
    /// Their total size in bytes.
    pub total_size: u64,
    /// The newest modification time of any file or folder inside, in nanoseconds since the Unix
    /// epoch.
    pub newest_mtime_ns: i64,
    /// The newest status-change time (`ctime`) of any file or folder inside, in nanoseconds since
    /// the Unix epoch. Unlike the modification time, no program can set it back, so a file
    /// replaced with an old modification time still shows. `None` where the platform has none.
    pub newest_ctime_ns: Option<i64>,
    /// The folder's inode: replacing the whole folder (as an install does) changes it. `0` where
    /// the platform has none.
    pub inode: u64,
}

/// A folder's hashes, and the signature the folder had when they were computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedHashes {
    /// The folder's name in `Interface/AddOns`.
    pub folder: String,
    pub signature: FolderSignature,
    /// The version of the hashing rules that computed them: hashes from other rules don't count.
    pub algorithm: u32,
    /// The CurseForge fingerprint, if the folder has one.
    pub fingerprint: Option<u32>,
    /// The Wago hash, if the folder has one.
    pub wago_hash: Option<String>,
}
