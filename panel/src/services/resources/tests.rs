use super::*;

fn sample(user: u64, idle: u64, ticks: u64, start: u64) -> Snapshot {
    Snapshot::usb(true, |script| {
        assert!(script.contains("/proc/[0-9]*/stat"));
        assert!(!script.contains("cmdline"));
        Some(
            format!(
                "cpu  {user} 0 0 {idle} 0 0 0 0 200 0\n\
             cpu2 {user} 0 0 {idle} 0 0 0 0 0 0\n@@\r\n\
             MemTotal: 225280 kB\nMemFree: 4000 kB\nMemAvailable: 86016 kB\n@@\n\
             Filesystem 1K-blocks Used Available Use% Mounted on\n\
             /dev/data 114688 93184 21504 81% /data\n@@\n\
             112 (air ) panel) S 1 2 3 4 5 6 7 8 9 10 {ticks} 3 0 0 0 0 1 0 {start} 12345 512 0\n\
             113 (broken) S 1 2\n"
            )
            .into_bytes(),
        )
    })
    .unwrap()
}

#[test]
fn cpu_uses_deltas_and_rss_uses_device_pages() {
    let mut res = Resources::live(|_| None);
    res.apply(sample(100, 50, 5, 800));
    assert_eq!(res.history[59], None);
    assert_eq!(res.processes.len(), 1);
    assert_eq!(res.processes[0].cpu, None);
    res.apply(sample(125, 125, 17, 800));
    assert_eq!(res.history[59], Some(25));
    assert_eq!(res.cores, [None, None, Some(25), None]);
    assert_eq!(res.processes[0].name, "air ) panel");
    assert_eq!(res.processes[0].cpu, Some(12.));
    assert_eq!(res.processes[0].mib, 2.);
    let [mem, disk] = res.capacities();
    assert!(mem.unwrap().available);
    assert_eq!(mem.unwrap().free, 84 * 1024);
    assert_eq!(disk.unwrap().total, 112 * 1024);
    assert_eq!(disk.unwrap().free, 21 * 1024);
    res.apply(sample(160, 190, 20, 900));
    assert_eq!(res.processes[0].cpu, None);
    assert_eq!(res.history[58], Some(25));
    res.apply(sample(1, 2, 4, 42));
    assert_eq!(res.history[59], None);
    res.steps = 60;
    res.apply(sample(20, 90, 6, 42));
    assert!(res.history.iter().all(Option::is_none));
}

#[test]
fn overview_avoids_process_queries_and_uses_memfree_on_stock_linux() {
    let snap = Snapshot::usb(false, |cmd| {
        assert!(!cmd.contains("[0-9]"));
        Some(b"@@\nMemTotal: 2048 kB\nMemFree: 100 kB\n@@\ndf failed\n@@\n".to_vec())
    })
    .unwrap();
    let mem = snap.memory.unwrap();
    assert!(!mem.available);
    assert_eq!(mem.free, 100);
    assert!(snap.disk.is_none());
    assert!(Snapshot::usb(true, |_| None).is_none());
    assert!(Snapshot::usb(true, |_| Some(b"partial".to_vec())).is_none());
}

#[test]
fn a_summary_reply_cannot_end_loading_or_replace_the_process_table() {
    let now = Instant::now();
    let mut res = Resources::live(|_| None);
    assert!(res.loading_processes());
    assert!(!Resources::default().loading_processes());
    res.last = Some(now);
    let finish = |r: &mut Resources, processes, reply| {
        let job = thread::spawn(move || reply);
        while !job.is_finished() {
            thread::yield_now();
        }
        r.pending = Some(Query { job, processes });
        assert!(r.poll(now, true, true));
    };
    finish(&mut res, false, None);
    assert!(res.loading_processes());
    finish(&mut res, true, Some(sample(10, 30, 3, 200)));
    assert!(!res.loading_processes());
    assert_eq!(res.processes.len(), 1);
    res.poll(now, true, false);
    assert!(res.loading_processes());
    assert!(res.processes.is_empty());
    finish(&mut res, true, None);
    assert!(!res.loading_processes());
    assert!(res.processes.is_empty());
}
