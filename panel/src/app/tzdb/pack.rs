//! Build a searchable index without duplicating TZif data for aliases.
use miniz_oxide::deflate::compress_to_vec_zlib;
use std::{collections::BTreeMap, fs, io::Write, path::Path};

const BLOCK_SIZE: usize = 16 * 1024;

pub fn build(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(out)?;
    let names: BTreeMap<_, _> = jiff_tzdb::available()
        .map(|name| (name, jiff_tzdb::get(name).unwrap().1))
        .collect();
    let mut rules: Vec<_> = names.values().copied().collect();
    // TZif ends with the rule for future transitions. Group similar tails
    // together so that zones with related transitions share a dictionary.
    rules.sort_unstable_by(|a, b| a.iter().rev().cmp(b.iter().rev()));
    rules.dedup();

    let mut blocks = vec![Vec::new()];
    let mut offsets = BTreeMap::new();
    for bytes in rules {
        assert!(bytes.len() <= BLOCK_SIZE, "TZif record exceeds block size");
        if blocks.last().unwrap().len() + bytes.len() > BLOCK_SIZE {
            blocks.push(Vec::new());
        }
        let index = blocks.len() - 1;
        let block = &mut blocks[index];
        let start = block.len();
        block.extend_from_slice(bytes);
        offsets.insert(bytes, (index, start, block.len()));
    }

    let mut file = fs::File::create(out.join("index.rs"))?;
    writeln!(file, "const BLOCK_SIZE: usize = {BLOCK_SIZE};")?;
    writeln!(file, "static BLOCKS: &[&[u8]] = &[")?;
    for (i, block) in blocks.iter().enumerate() {
        fs::write(out.join(format!("{i}.z")), compress_to_vec_zlib(block, 9))?;
        writeln!(file, "include_bytes!(\"{i}.z\"),")?;
    }
    writeln!(file, "];")?;
    writeln!(file, "static ZONES: &[(&str, u16, u16, u16)] = &[")?;
    for (name, bytes) in names {
        let (block, start, end) = offsets[bytes];
        writeln!(file, "({name:?}, {block}, {start}, {end}),")?;
    }
    writeln!(file, "];")?;
    Ok(())
}
