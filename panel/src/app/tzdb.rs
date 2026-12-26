//! City search only needs exact names. Forecasts parse one zone on a cache miss.
#[cfg(not(feature = "packed-tzdb"))]
pub(super) fn name(key: &str) -> Option<&'static str> {
    let (name, _) = jiff_tzdb::get(key)?;
    (name == key).then_some(name)
}

#[cfg(not(feature = "packed-tzdb"))]
pub(super) fn with_rules<T>(key: &str, read: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    read(jiff_tzdb::get(key)?.1)
}

#[cfg(feature = "packed-tzdb")]
pub(super) use packed::{name, with_rules};

#[cfg(feature = "packed-tzdb")]
mod packed {
    use miniz_oxide::inflate::decompress_slice_iter_to_slice;

    include!(concat!(env!("OUT_DIR"), "/zones/index.rs"));

    fn lookup(key: &str) -> Option<(&'static str, u16, u16, u16)> {
        let i = ZONES.binary_search_by(|entry| entry.0.cmp(key)).ok()?;
        Some(ZONES[i])
    }

    pub(in crate::app) fn name(key: &str) -> Option<&'static str> {
        Some(lookup(key)?.0)
    }

    pub(in crate::app) fn with_rules<T>(
        key: &str,
        read: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Option<T> {
        let (_, block, start, end) = lookup(key)?;
        let compressed = *BLOCKS.get(usize::from(block))?;
        let mut bytes = vec![0; BLOCK_SIZE];
        let n =
            decompress_slice_iter_to_slice(&mut bytes, std::iter::once(compressed), true, false)
                .ok()?;
        read(bytes[..n].get(usize::from(start)..usize::from(end))?)
    }

    #[test]
    fn all_names_and_aliases_preserve_the_original_rules() {
        assert_eq!(ZONES.len(), jiff_tzdb::available().count());
        for key in jiff_tzdb::available() {
            assert_eq!(name(key), Some(key));
            let original = jiff_tzdb::get(key).unwrap().1;
            assert_eq!(
                with_rules(key, |bytes| Some(bytes == original)),
                Some(true),
                "{key}"
            );
        }
        for key in ["", "Europe/london", "America/Unknown"] {
            assert!(name(key).is_none());
            assert!(with_rules(key, |_| Some(())).is_none());
        }
    }
}
