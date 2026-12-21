//! The pipeline cache kept between runs: what the driver learned compiling pipelines, so that
//! the next start creates them faster.
//!
//! The engine keeps one `vk::PipelineCache` for the device. It is loaded from the app's storage
//! (`FeatherApp::storage`) when the engine starts, used for every pipeline it creates, and saved
//! when the app is suspended (on Android the process may be killed afterwards) and when the
//! engine is destroyed. Data written by another device or driver is not passed to the driver.

use anyhow::Result;
use vulkanalia::prelude::v1_0::*;

use super::storageprovider::StorageProvider;

/// The file in the app's storage holding the cache.
pub const PIPELINE_CACHE_FILE: &str = "feather/pipeline_cache.bin";

/// Length of the cache data's header (`VK_PIPELINE_CACHE_HEADER_VERSION_ONE`).
const HEADER_LENGTH: usize = 32;

/// What identifies the device and driver that wrote cache data: its header must match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheIdentity {
    pub vendor_id: u32,
    pub device_id: u32,
    pub uuid: [u8; 16],
}

impl CacheIdentity {
    pub fn of(properties: &vk::PhysicalDeviceProperties) -> Self {
        Self {
            vendor_id: properties.vendor_id,
            device_id: properties.device_id,
            uuid: *properties.pipeline_cache_uuid,
        }
    }

    /// Whether `data` starts with a version one header written for this device and driver.
    /// The header's fields are in the device's byte order, little-endian on every platform the
    /// engine runs on.
    pub fn matches(&self, data: &[u8]) -> bool {
        if data.len() < HEADER_LENGTH {
            return false;
        }
        let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        word(0) as usize >= HEADER_LENGTH
            && word(4) == vk::PipelineCacheHeaderVersion::ONE.as_raw() as u32
            && word(8) == self.vendor_id
            && word(12) == self.device_id
            && data[16..32] == self.uuid
    }
}

/// Creates the device's pipeline cache, filled with the data saved in `storage` if it was
/// written by this device and driver. Problems reading the file are logged; the cache then
/// starts empty.
pub unsafe fn create_pipeline_cache(
    device: &Device,
    identity: CacheIdentity,
    storage: Option<&dyn StorageProvider>,
) -> Result<vk::PipelineCache> {
    let saved = match storage.map(|s| s.read(PIPELINE_CACHE_FILE)) {
        Some(Ok(Some(data))) if identity.matches(&data) => {
            log::info!("Pipeline cache: {} KB loaded.", data.len() / 1024);
            data
        }
        Some(Ok(Some(_))) => {
            log::info!("Pipeline cache: saved data is from another device or driver; not used.");
            Vec::new()
        }
        Some(Err(e)) => {
            log::warn!("Pipeline cache: reading {PIPELINE_CACHE_FILE} failed: {e:#}");
            Vec::new()
        }
        Some(Ok(None)) | None => Vec::new(),
    };
    let info = vk::PipelineCacheCreateInfo::builder().initial_data(&saved);
    match device.create_pipeline_cache(&info, None) {
        Ok(cache) => Ok(cache),
        // A driver may refuse data it accepted the header of; start empty instead.
        Err(e) if !saved.is_empty() => {
            log::warn!("Pipeline cache: the driver refused the saved data ({e}); starting empty.");
            let info = vk::PipelineCacheCreateInfo::builder();
            Ok(device.create_pipeline_cache(&info, None)?)
        }
        Err(e) => Err(e.into()),
    }
}

/// Writes the cache's data to `storage`. Problems are logged, not returned: losing the cache
/// only makes the next start slower.
pub unsafe fn save_pipeline_cache(
    device: &Device,
    cache: vk::PipelineCache,
    storage: Option<&dyn StorageProvider>,
) {
    let Some(storage) = storage else {
        return;
    };
    if cache.is_null() {
        return;
    }
    match device.get_pipeline_cache_data(cache) {
        Ok(data) => match storage.write(PIPELINE_CACHE_FILE, &data) {
            Ok(()) => log::info!("Pipeline cache: {} KB saved.", data.len() / 1024),
            Err(e) => log::warn!("Pipeline cache: writing {PIPELINE_CACHE_FILE} failed: {e:#}"),
        },
        Err(e) => log::warn!("Pipeline cache: getting its data failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: CacheIdentity = CacheIdentity {
        vendor_id: 0x5143,
        device_id: 0x3606_0201,
        uuid: [7; 16],
    };

    fn header(length: u32, version: u32, vendor: u32, device: u32, uuid: [u8; 16]) -> Vec<u8> {
        let mut data = Vec::new();
        for word in [length, version, vendor, device] {
            data.extend(word.to_le_bytes());
        }
        data.extend(uuid);
        data.extend([0xAB; 100]); // the driver's own data
        data
    }

    #[test]
    fn data_from_this_device_and_driver_matches() {
        assert!(IDENTITY.matches(&header(32, 1, 0x5143, 0x3606_0201, [7; 16])));
    }

    #[test]
    fn data_from_elsewhere_or_damaged_does_not_match() {
        let good = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut data = header(32, 1, 0x5143, 0x3606_0201, [7; 16]);
            f(&mut data);
            IDENTITY.matches(&data)
        };
        assert!(!good(&|d| d[8] ^= 1)); // another vendor
        assert!(!good(&|d| d[12] ^= 1)); // another device
        assert!(!good(&|d| d[20] ^= 1)); // another driver (cache UUID)
        assert!(!good(&|d| d[4] = 2)); // an unknown header version
        assert!(!good(&|d| d[0] = 16)); // a header too short
        assert!(!good(&|d| d.truncate(31))); // cut off
        assert!(!IDENTITY.matches(&[]));
    }
}
