use std::path::Path;

pub trait PlatformOps: Send + Sync {
    fn volume_id(&self, path: &Path) -> Option<String>;
    fn fs_type(&self, path: &Path) -> Option<String>;
    fn free_bytes(&self, path: &Path) -> Option<u64>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemPlatform;

impl PlatformOps for SystemPlatform {
    fn volume_id(&self, path: &Path) -> Option<String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(path)
                .ok()
                .map(|metadata| metadata.dev().to_string())
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }

    fn fs_type(&self, _path: &Path) -> Option<String> {
        None
    }

    fn free_bytes(&self, path: &Path) -> Option<u64> {
        fs2::available_space(path).ok()
    }
}
