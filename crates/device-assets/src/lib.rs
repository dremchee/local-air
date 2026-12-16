//! Decode selected CGS1 Qt resources into memory.
#![forbid(unsafe_code)]
use anyhow::{ensure, Context, Result};
use flate2::read::ZlibDecoder;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

fn word<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N]> {
    Ok(bytes
        .get(offset..offset + N)
        .context("truncated resource")?
        .try_into()?)
}
fn le(b: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(word(b, at)?) as usize)
}
fn be(b: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_be_bytes(word(b, at)?) as usize)
}

type Table<'a> = BTreeMap<&'a str, &'a [u8]>;
fn collections(blob: &[u8]) -> Result<Vec<Table<'_>>> {
    ensure!(
        blob.starts_with(b"\x7fELF\x01\x01"),
        "expected little-endian 32-bit SnowApp"
    );
    let offset = le(blob, 32)?;
    let count = u16::from_le_bytes(word(blob, 48)?) as usize;
    let mut tables = Vec::new();
    for i in 0..count {
        let table = offset + i * 40;
        if le(blob, table + 4)? != 2 {
            continue;
        }
        let names = le(blob, offset + le(blob, table + 24)? * 40 + 16)?;
        let first = le(blob, table + 16)?;
        let step = le(blob, table + 36)?;
        ensure!(step >= 16);
        for at in (first..first + le(blob, table + 20)?).step_by(step) {
            let field = blob
                .get(names + le(blob, at)?..)
                .context("invalid symbol")?
                .split(|&c| c == 0)
                .next()
                .unwrap();
            let Ok(field) = std::str::from_utf8(field) else {
                continue;
            };
            let index = u16::from_le_bytes(word(blob, at + 14)?) as usize;
            if !field.contains("qt_resource_") || index >= count {
                continue;
            }
            let section = offset + index * 40;
            let start = le(blob, at + 4)?
                .checked_sub(le(blob, section + 12)?)
                .context("invalid resource offset")?
                + le(blob, section + 16)?;
            let key = field.rsplit('_').next().unwrap();
            if key == "struct" {
                tables.push(Table::new());
            }
            tables.last_mut().context("missing tree")?.insert(
                key,
                blob.get(start..start + le(blob, at + 8)?)
                    .context("truncated Qt data")?,
            );
        }
    }
    Ok(tables)
}
fn visit(
    table: &Table,
    index: usize,
    prefix: &str,
    wanted: &mut BTreeSet<&str>,
    icons: &mut Icons,
) -> Result<()> {
    let data = table.get("data").context("missing data")?;
    let names = table.get("name").context("missing names")?;
    let tree = table.get("struct").context("missing tree")?;
    let at = index * 22;
    let offset = be(tree, at)?;
    let flags = u16::from_be_bytes(word(tree, at + 4)?);
    let len = u16::from_be_bytes(word(names, offset)?) as usize;
    let label = names
        .get(offset + 6..offset + 6 + 2 * len)
        .context("truncated name")?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_be_bytes(*b))
        .collect::<Vec<_>>();
    let path = if index == 0 {
        String::new()
    } else {
        format!("{prefix}/{}", String::from_utf16(&label)?)
    };
    if flags & 2 != 0 {
        let first = be(tree, at + 10)?;
        let end = first + be(tree, at + 6)?;
        ensure!(
            first > index && end <= tree.len() / 22 && path.len() < 4096,
            "invalid Qt tree"
        );
        for child in first..end {
            visit(table, child, &path, wanted, icons)?;
        }
    } else if wanted.remove(path.as_str()) {
        let offset = be(tree, at + 10)?;
        let raw = data
            .get(offset + 4..offset + 4 + be(data, offset)?)
            .context("invalid image")?;
        let mut decoded = vec![];
        let bytes = if flags & 1 != 0 {
            let size = be(raw, 0)?;
            ensure!(size <= 32 * 1024 * 1024);
            ZlibDecoder::new(&raw[4..])
                .take(size as u64 + 1)
                .read_to_end(&mut decoded)?;
            ensure!(decoded.len() == size);
            &decoded[..]
        } else {
            raw
        };
        let prefix = if path.starts_with("/screensaver/flip/small/") {
            "small_"
        } else if path == "/main/label/about.png" {
            "tvoc_"
        } else {
            ""
        };
        let name = format!("{prefix}{}", path.rsplit('/').next().unwrap());
        ensure!(
            icons.insert(name, bytes.to_vec()).is_none(),
            "duplicate icon"
        );
    }
    Ok(())
}

pub type Icons = BTreeMap<String, Vec<u8>>;

/// Only parse the original CGS1 4.1.8_0287 executable or its known dashboard variant.
/// Hash the very same bytes we read as data. Never execute the vendor application.
pub fn icons(app: &Path) -> Result<Icons> {
    let blob = fs::read(app)?;
    let hash = format!("{:x}", Sha256::digest(&blob));
    ensure!(
        matches!(
            hash.as_str(),
            "a39016531620a874668ee322f0e976f48e47943742c54c8a7291b9e830c91abb"
                | "11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598"
        ),
        "unsupported SnowApp"
    );
    let mut icons = Icons::new();
    let mut wanted = include_str!("assets.txt").lines().collect::<BTreeSet<_>>();
    for table in collections(&blob)? {
        visit(&table, 0, "", &mut wanted, &mut icons)?;
    }
    ensure!(wanted.is_empty(), "missing resources: {wanted:?}");
    Ok(icons)
}
