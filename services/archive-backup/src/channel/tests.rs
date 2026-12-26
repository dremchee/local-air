use super::*;
use std::{
    env, fs,
    os::fd::AsFd,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const CHILD: &str = "LOCAL_AIR_TEST_ARCHIVE";

#[test]
fn helper() {
    if let Some(dir) = env::var_os(CHILD) {
        let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned().unwrap());
        serve_at(Path::new(&dir), socket).unwrap();
    }
}

fn helper_command(dir: &Path) -> Command {
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.args(["--exact", "channel::tests::helper"])
        .env(CHILD, dir);
    cmd
}

#[test]
fn independent_processes_share_only_the_confirmed_restore() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let dir = env::temp_dir().join(format!("archive-test-{}-{now}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("history.sqlite3")).unwrap();
    db.execute_batch(
        "PRAGMA application_id=0x4c414831; PRAGMA user_version=1;
        CREATE TABLE readings(slot_ms INTEGER,is_quarter INTEGER,observed_ms INTEGER,
            co2 REAL,temperature REAL,humidity REAL,tvoc REAL,PRIMARY KEY(slot_ms,is_quarter));
        CREATE TABLE particles(slot_ms INTEGER,is_quarter INTEGER,observed_ms INTEGER,value REAL);
        CREATE TABLE display_changes(slot_ms INTEGER PRIMARY KEY,observed_ms INTEGER,
            co2 REAL,temperature REAL,humidity REAL,tvoc REAL,pm25 REAL);",
    )
    .unwrap();
    let mut command = helper_command(&dir);
    let step = air_sensors::archive::STEP;
    let end = now / step * step;
    let rows = (0..air_sensors::archive::QUARTERS)
        .rev()
        .map(|n| {
            let t = end - step * n as u64;
            Quarter(
                t,
                t,
                [Some(712.), Some(23.625), Some(45.), None, Some(11.)],
                Some([None, Some(23.3125), None, None, None]),
            )
        })
        .collect();
    let record = vec![111; MAX_RECORD];
    let merge = Request::Merge {
        rows,
        record: record.clone(),
    };
    assert!(matches!(
        run(&mut command, &Request::Pending),
        Ok(Ok(Reply::Pending(None)))
    ));
    assert!(run(&mut command, &merge).is_err());
    fs::write(dir.join(device_paths::RESTORE_MARKER), b"marker").unwrap();
    assert!(
        matches!(run(&mut command, &merge).unwrap(), Ok(Reply::Added(n)) if n >= air_sensors::archive::QUARTERS-1)
    );
    assert!(matches!(run(&mut command, &merge).unwrap(), Err(409)));
    assert!(
        matches!(run(&mut command, &Request::Pending).unwrap(), Ok(Reply::Pending(Some(r))) if r == record)
    );
    assert!(matches!(
        run(&mut command, &Request::Finish(vec![1])).unwrap(),
        Err(409)
    ));
    assert!(matches!(
        run(&mut command, &Request::Finish(record)).unwrap(),
        Ok(Reply::Finished)
    ));
    assert!(matches!(
        run(&mut command, &Request::Pending).unwrap(),
        Ok(Reply::Pending(None))
    ));
    let Ok(Reply::Rows(rows)) = run(&mut command, &Request::Read).unwrap() else {
        panic!()
    };
    assert_eq!(rows.last().unwrap().0, end);
    assert_eq!(rows.last().unwrap().3.unwrap()[1], Some(23.3125));
    drop(db);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn disconnect_and_oversize_never_start_an_import() {
    let dir = env::temp_dir().join(format!("archive-lock-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for size in [3, LIMIT + 1] {
        let (mut client, server) = UnixStream::pair().unwrap();
        std::thread::scope(|s| {
            let child = s.spawn(|| serve_at(&dir, server));
            let mut ready = [0];
            client.read_exact(&mut ready).unwrap();
            assert!(fs::File::open(&dir).unwrap().try_lock().is_err());
            client.write_all(&(size as u32).to_be_bytes()).unwrap();
            drop(client);
            assert!(child.join().unwrap().is_err());
        });
    }
    fs::remove_dir(dir).unwrap();
}
