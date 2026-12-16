//! One USB read for a point in the memory and NAND log.
use super::*;
const COLLECT: &str = r#"grep -q '^/dev/rknand_data /data ext4 ' /proc/mounts &&
read -r uptime rest </proc/uptime && printf 'uptime=%s\n' "$uptime" &&
read -r boot </proc/sys/kernel/random/boot_id && printf 'boot=%s\n' "$boot" &&
grep '^MemFree:' /proc/meminfo &&
read -r writes </sys/fs/ext4/rknand_data/session_write_kbytes &&
printf 'writes=%s\n' "$writes" || exit 1
grep -E '^(avg|min|max)_EC[[:space:]]*=' /proc/rknand 2>/dev/null || :"#;

#[derive(Debug)]
pub struct Sample {
    boot: String,
    uptime: Duration,
    free: u64,
    writes: u64,
    counts: [Option<u64>; 3],
}
const KEYS: [&str; 3] = ["avg_EC", "min_EC", "max_EC"];

fn parse(raw: &str) -> Option<Sample> {
    let boot = pattern!(r"(?m)^boot=([a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})$")
        .captures(raw)?[1]
        .to_owned();
    let uptime = pattern!(r"(?m)^uptime=([0-9]+(?:\.[0-9]+)?)$").captures(raw)?[1]
        .parse()
        .ok()?;
    let free = pattern!(r"(?m)^MemFree:[ \t]+([0-9]+)[ \t]+kB$").captures(raw)?[1]
        .parse()
        .ok()?;
    let writes = pattern!(r"(?m)^writes=([0-9]+)$").captures(raw)?[1]
        .parse()
        .ok()?;
    let mut counts = [None; 3];
    for c in pattern!(r"(?m)^((?:avg|min|max)_EC)[ \t]*=[ \t]*0x([a-fA-F0-9]+)[ \t]*$")
        .captures_iter(raw)
    {
        let index = KEYS.iter().position(|k| *k == &c[1])?;
        counts[index] = u64::from_str_radix(&c[2], 16).ok();
    }
    Some(Sample {
        boot,
        uptime: Duration::try_from_secs_f64(uptime).ok()?,
        free,
        writes,
        counts,
    })
}
pub fn read() -> Option<Sample> {
    parse(&adb_timeout(&["shell", COLLECT], 10).ok()?)
}
pub fn describe(current: Option<&Sample>, previous: Option<&Sample>) -> String {
    let Some(s) = current else {
        return "metrics unavailable (USB or device counters)".into();
    };
    let delta = match previous {
        Some(p) if s.boot == p.boot && s.uptime > p.uptime && s.writes >= p.writes => format!(
            "{} KiB/{:.2}s",
            s.writes - p.writes,
            (s.uptime - p.uptime).as_secs_f64()
        ),
        _ => "n/a".into(),
    };
    let mut line = format!(
        "uptime={:.2}s MemFree={} KiB /data written={} KiB delta={delta}",
        s.uptime.as_secs_f64(),
        s.free,
        s.writes
    );
    for (k, v) in KEYS.iter().zip(s.counts) {
        line.push_str(&format!(
            " {k}={}",
            v.map_or_else(|| "n/a".into(), |v| v.to_string())
        ));
    }
    line
}
#[cfg(test)]
mod tests {
    use super::*;
    const RAW:&str="uptime=100.25\nboot=12345678-9abc-4def-8123-456789abcdef\nMemFree:       62640 kB\nwrites=878\navg_EC = 0x4e66\nmax_EC = 0x4fe7\nmin_EC = 0x4d6a\n";
    #[test]
    fn parse_counters() {
        let s = parse(RAW).unwrap();
        assert_eq!(
            (s.free, s.writes, s.counts),
            (62640, 878, [Some(20070), Some(19818), Some(20455)])
        );
        assert_eq!(
            parse(&RAW.replace("0x4e66", "invalid")).unwrap().counts[0],
            None
        );
        assert!(parse(&RAW.replace("writes=878", "writes=")).is_none());
        assert!(describe(None, Some(&s)).contains("unavailable"));
    }
    #[test]
    fn contiguous_samples() {
        let mut prev = parse(RAW).unwrap();
        let s = parse(&RAW.replace("100.25", "159.20").replace("878", "885")).unwrap();
        let line = describe(Some(&s), Some(&prev));
        assert!(line.contains("delta=7 KiB/58.95s") && !line.contains(&s.boot));
        prev.writes = 1000;
        for old in [None, Some(&prev), Some(&s)] {
            assert!(describe(Some(&s), old).contains("delta=n/a"))
        }
        prev.writes = 100;
        prev.boot.clear();
        assert!(describe(Some(&s), Some(&prev)).contains("delta=n/a"));
    }
}
