use super::*;
use std::io::ErrorKind;

const ROUTER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);

const ROUTER_B: Ipv4Addr = Ipv4Addr::new(192, 168, 2, 1);
const PUBLIC: Ipv4Addr = Ipv4Addr::new(8, 8, 8, 8);

fn attempt(ip: Ipv4Addr, reply: Reply) -> Attempt {
    Attempt {
        server: Some(ip),
        reply,
    }
}

fn network(dns: Ipv4Addr, local: Option<Ipv4Addr>) -> Network {
    Network {
        lease: None,
        local: local.into_iter().collect(),
        dns: vec![dns.into()],
        servers: Vec::new(),
    }
}

fn client_on(dns: Ipv4Addr, local: Option<Ipv4Addr>) -> Client {
    Client {
        network: Some(network(dns, local)),
        ..Client::default()
    }
}

#[test]
fn public_service_rejects_non_public_dns_answers() {
    for addr in [
        "0.0.0.1",
        "10.1.1.1",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.1.1",
        "172.16.0.1",
        "192.168.1.1",
        "198.18.0.1",
        "203.0.113.1",
        "224.0.0.1",
        "255.255.255.255",
    ] {
        assert!(!public(addr.parse().unwrap()), "{addr}");
    }
    assert!(public(Ipv4Addr::new(8, 8, 8, 8)));
}

#[test]
fn only_a_fresh_consistent_pair_reaches_the_caller() {
    let start = Instant::now();
    for (gap, drift, age, status, valid) in [
        (15999, 0, 0, Status::Checking, false),
        (16000, 250, 5000, Status::Checking, true),
        (16000, 251, 0, Status::Conflict, false),
        (60000, 0, 0, Status::Checking, true),
        (60001, 0, 0, Status::Checking, false),
        (20000, 0, 5001, Status::Unavailable, false),
    ] {
        let mut client = Client::default();
        let at = start + Duration::from_millis(gap);
        assert!(client.receive(start, start, Ok((start, 1000))).is_none());
        let second = client.receive(
            start,
            at + Duration::from_millis(age),
            Ok((at, 1000 + gap + drift)),
        );
        assert_eq!(
            second.map(|a| (a.tick, a.ms)),
            valid.then_some((gap, 1000 + gap + drift))
        );
        assert_eq!(client.status(), status);
    }
}

#[test]
fn dhcp_failure_requires_two_public_samples_then_retries_dhcp_next_hour() {
    let mut client = client_on(ROUTER, Some(ROUTER));
    let start = Instant::now();
    client.source = client.select(start).unwrap();
    assert_eq!(client.source, Source::Dhcp(ROUTER));
    assert!(client.receive(start, start, Ok((start, 1))).is_none());
    client.receive(start, start, Err(ErrorKind::TimedOut.into()));
    assert_eq!(client.status(), Status::Unavailable);
    assert_eq!(client.dhcp[&ROUTER].seconds, 30);
    assert_eq!(client.select(start), None);
    let at = client.due.unwrap();
    client.source = client.select(at).unwrap();
    assert_eq!(client.source, Source::Public);
    assert!(client.receive(start, at, Ok((at, 16001))).is_none());
    let next = at + Duration::from_secs(17);
    assert!(client.dhcp[&ROUTER].ready(next));
    assert_eq!(client.select(next), Some(Source::Public));
    assert!(client.receive(start, next, Ok((next, 33001))).is_some());
    client.finish(Status::Synced);
    assert_eq!(client.select(next), None);
    assert_eq!(
        client.select(client.due.unwrap()),
        Some(Source::Dhcp(ROUTER))
    );
    client.lost_clock();
    assert_eq!(client.status(), Status::Checking);
    assert_eq!(client.select(next), Some(Source::Dhcp(ROUTER)));
}

#[test]
fn valid_dhcp_server_on_reconnect_replaces_the_hour_wait_after_public_sync() {
    let t0 = Instant::now();
    // DHCP supplied no usable NTP server, so only the public fallback exists.
    let mut client = client_on(ROUTER, None);
    client.source = client.select(t0).unwrap();
    assert_eq!(client.source, Source::Public);
    let second = t0 + Duration::from_secs(INTERVAL);
    assert!(client.receive(t0, t0, Ok((t0, 1000))).is_none());
    assert!(client.receive(t0, second, Ok((second, 17_000))).is_some());
    client.schedule(Status::Synced, second);
    assert_eq!(client.status(), Status::Synced);
    assert_eq!(client.due, Some(second + Duration::from_secs(HOUR)));

    // Reconnect shortly after: same resolver, but DHCP now names a server.
    let back = second + Duration::from_secs(5);
    let renewed = || Some(network(ROUTER, Some(ROUTER)));
    let unexpected = |_| panic!("unexpected worker");
    client.poll_with(t0, None, || second + Duration::from_secs(1), unexpected);
    assert_eq!(client.status(), Status::Off);
    client.poll_with(t0, renewed(), || back, unexpected);
    assert_eq!(client.status(), Status::Checking);
    assert!(client.worker.is_none());
    let due = back + Duration::from_secs(INTERVAL);
    assert_eq!(client.select(due - Duration::from_secs(1)), None);
    assert_eq!(client.select(due), Some(Source::Dhcp(ROUTER)));
}

#[test]
fn a_single_conflicting_dhcp_server_cannot_starve_the_public_fallback() {
    let start = Instant::now();
    let interval = Duration::from_secs(INTERVAL);
    for dns in [true, false] {
        let mut client = client_on(ROUTER, Some(ROUTER));
        if !dns {
            client.network.as_mut().unwrap().dns.clear();
        }
        client.source = client.select(start).unwrap();
        assert_eq!(client.source, Source::Dhcp(ROUTER));
        client.receive(start, start, Ok((start, 1_000)));
        let at = start + interval;
        assert!(client.receive(start, at, Ok((at, 17_251))).is_none());
        assert_eq!(client.status(), Status::Conflict);
        assert!(client.first.is_none());
        assert_eq!(
            client.select(at + interval - Duration::from_millis(1)),
            None
        );
        assert_eq!(client.select(at + interval), dns.then_some(Source::Public));
        // Even a delayed poll after the LAN backoff must give DNS a turn.
        let late = at + Duration::from_secs(31);
        if !dns {
            assert_eq!(client.select(late), Some(Source::Dhcp(ROUTER)));
            continue;
        }
        assert_eq!(client.select(late), Some(Source::Public));
        client.source = Source::Resolved(PUBLIC);
        assert!(client.receive(start, late, Ok((late, 48_000))).is_none());
        let next = late + interval;
        assert_eq!(client.select(next), Some(Source::Resolved(PUBLIC)));
        assert_eq!(
            client.receive(start, next, Ok((next, 64_000))).unwrap().ms,
            64_000
        );
        client.schedule(Status::Synced, next);
        assert_eq!(
            client.select(next + Duration::from_secs(HOUR)),
            Some(Source::Dhcp(ROUTER))
        );
    }
}

#[test]
fn reconnect_even_with_identical_lease_waits_for_the_resolver_to_settle() {
    let now = Instant::now();
    let mut client = client_on(ROUTER, Some(ROUTER));
    client.status = Status::Checking;
    client.due = Some(now + Duration::from_secs(2));
    client.poll(now, None);
    client.poll(now, Some(network(ROUTER, Some(ROUTER))));
    assert_eq!(client.select(now + Duration::from_secs(INTERVAL - 1)), None);
    assert_eq!(
        client.select(client.due.unwrap()),
        Some(Source::Dhcp(ROUTER))
    );
}

#[test]
fn late_cancelled_dns_does_not_restart_the_new_network_delay() {
    let now = Instant::now();
    let mut client = client_on(ROUTER, None);
    let (tx, result) = mpsc::channel();
    client.worker = Some(Worker {
        active: Some(Arc::new(())),
        result,
    });
    let moved = || Some(network(ROUTER_B, None));
    let no_launch = |_| panic!("unexpected worker");
    client.poll_with(now, moved(), || now, no_launch);
    let due = client.due.unwrap();
    tx.send(attempt(PUBLIC, Err(ErrorKind::TimedOut.into())))
        .unwrap();
    assert!(client
        .poll_with(now, moved(), || due - Duration::from_secs(1), no_launch)
        .is_none());
    assert_eq!(client.due, Some(due));
    assert_eq!(client.select(due), Some(Source::Public));
}

#[test]
fn slow_cancelled_resolver_cannot_hold_up_a_pair_on_the_new_lan() {
    let origin = Instant::now();
    let interval = Duration::from_secs(INTERVAL);
    let at = origin + interval;
    for refusal in [false, true] {
        let mut client = client_on(ROUTER, None);
        let (old_tx, result) = mpsc::channel();
        let active = Arc::new(());
        let token = Arc::downgrade(&active);
        client.worker = Some(Worker {
            active: Some(active),
            result,
        });
        let moved = || Some(network(ROUTER_B, Some(ROUTER_B)));
        let unexpected = |_| panic!("unexpected worker");
        client.poll_with(origin, moved(), || origin, unexpected);
        assert!(token.upgrade().is_none());
        let local = |reply_time, ms| {
            move |source| {
                assert_eq!(source, Source::Dhcp(ROUTER_B));
                let (tx, result) = mpsc::channel();
                tx.send(attempt(ROUTER_B, Ok((reply_time, ms)))).unwrap();
                Ok(Worker {
                    active: Some(Arc::new(())),
                    result,
                })
            }
        };
        client.poll_with(origin, moved(), || at, local(at, 16_000));
        assert!(client.worker.is_some() && client.cancelled_public.is_some());
        assert!(client
            .poll_with(origin, moved(), || at, unexpected)
            .is_none());
        assert_eq!(client.first.unwrap().ms, 16_000);
        let second = at + interval;
        client.poll_with(origin, moved(), || second, local(second, 32_000));
        old_tx
            .send(attempt(
                PUBLIC,
                if refusal {
                    Err(io::Error::other(sntp::KissOfDeath))
                } else {
                    Ok((second, 500_000))
                },
            ))
            .unwrap();
        let sample = client
            .poll_with(origin, moved(), || second, unexpected)
            .unwrap();
        assert_eq!(sample.ms, 32_000);
        assert!(client.cancelled_public.is_none());
        assert_eq!(client.public_limit.is_some(), refusal);
        assert!(client.dhcp.is_empty());
        assert_eq!(client.source, Source::Dhcp(ROUTER_B));
    }
}

#[test]
fn a_local_write_failure_keeps_backoff_without_contacting_another_server() {
    let now = Instant::now();
    let mut client = client_on(ROUTER, Some(ROUTER));
    client.network.as_mut().unwrap().local.push(ROUTER_B);
    client.source = client.select(now).unwrap();
    client.schedule(Status::Failed, now);
    assert_eq!(client.select(now + Duration::from_secs(INTERVAL)), None);
    assert_eq!(
        client.select(now + Duration::from_secs(30)),
        Some(Source::Dhcp(ROUTER))
    );
}

#[test]
fn retries_back_off_and_honor_kiss_of_death_across_toggles() {
    let mut client = client_on(ROUTER, None);
    let now = Instant::now();
    for (error, seconds) in [
        (ErrorKind::TimedOut.into(), 30),
        (ErrorKind::ConnectionRefused.into(), 60),
        (io::Error::other(sntp::KissOfDeath), HOUR),
    ] {
        client.receive(now, now, Err(error));
        assert!(client
            .select(now + Duration::from_secs(seconds - 1))
            .is_none());
    }
    client.poll(now, None);
    client.poll(now, Some(network(ROUTER, None)));
    assert!(client.worker.is_none());
    assert_eq!(
        client.select(client.public_limit.unwrap()),
        Some(Source::Public)
    );
}

#[test]
fn disabling_or_changing_dhcp_cancels_but_keeps_one_outstanding_job() {
    for enabled in [false, true] {
        let (tx, result) = mpsc::channel();
        let active = Arc::new(());
        let token = Arc::downgrade(&active);
        let mut client = Client {
            worker: Some(Worker {
                active: Some(active),
                result,
            }),
            ..client_on(ROUTER, None)
        };
        let now = Instant::now();
        let local = enabled.then_some(ROUTER);
        client.poll(now, enabled.then(|| network(ROUTER, local)));
        assert!(token.upgrade().is_none());
        assert!(client.poll(now, Some(network(ROUTER, local))).is_none());
        tx.send(attempt(PUBLIC, Ok((now, 1000)))).unwrap();
        assert!(client.poll(now, Some(network(ROUTER, local))).is_none());
        assert!(client.worker.is_none() && client.first.is_none());
    }
}

#[test]
fn dns_roam_drops_a_delayed_second_reply_without_option_42() {
    // In both networks the selected service is the public fallback.
    let now = Instant::now();
    let start = now - Duration::from_secs(INTERVAL);
    let mut client = client_on(ROUTER, None);
    let observe = |client: &mut Client, dns: Ipv4Addr| client.poll(start, Some(network(dns, None)));
    client.receive(start, start, Ok((start, 1_000)));

    let (tx, result) = mpsc::channel();
    client.worker = Some(Worker {
        active: Some(Arc::new(())),
        result,
    });
    tx.send(attempt(PUBLIC, Ok((now, 17_000)))).unwrap();
    assert!(
        observe(&mut client, ROUTER_B).is_none(),
        "a sample from A confirmed the clock after the switch to B"
    );
    assert!(client.first.is_none());
    assert!(client.worker.is_none());
    assert!(observe(&mut client, ROUTER).is_none());
    assert!(client.select(now).is_none());
    assert_eq!(client.select(client.due.unwrap()), Some(Source::Public));
}

#[test]
fn old_dhcp_timeout_does_not_delay_a_new_server_for_an_hour() {
    let now = Instant::now();
    let mut client = Client {
        source: Source::Dhcp(ROUTER),
        ..client_on(ROUTER, Some(ROUTER))
    };
    for _ in 0..9 {
        client.receive(now, now, Err(ErrorKind::TimedOut.into()));
    }
    assert_eq!(client.dhcp[&ROUTER].seconds, HOUR);
    let next = ROUTER_B;
    client.poll(now, Some(network(ROUTER_B, Some(next))));
    assert_eq!(client.select(client.due.unwrap()), Some(Source::Dhcp(next)));
}

#[test]
fn public_pair_keeps_one_endpoint_but_next_pair_resolves_again() {
    let now = Instant::now();
    let mut client = client_on(ROUTER, None);
    let (tx, result) = mpsc::channel();
    client.worker = Some(Worker {
        active: Some(Arc::new(())),
        result,
    });
    tx.send(attempt(PUBLIC, Ok((now, 1_000)))).unwrap();
    assert!(client.poll(now, Some(network(ROUTER, None))).is_none());
    assert_eq!(
        client.select(client.due.unwrap()),
        Some(Source::Resolved(PUBLIC))
    );
    let next = now + Duration::from_secs(INTERVAL);
    assert!(client.receive(now, next, Ok((next, 17_000))).is_some());
    client.schedule(Status::Synced, next);
    assert_eq!(client.select(client.due.unwrap()), Some(Source::Public));
}

#[test]
fn returning_during_a_retry_pause_does_not_claim_an_active_check() {
    let start = Instant::now();
    for (private, refused) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut lease = network(ROUTER, private.then_some(ROUTER_B));
        if private {
            lease.dns.clear();
        }
        let mut c = Client {
            network: Some(lease.clone()),
            ..Default::default()
        };
        c.source = c.select(start).unwrap();
        let failed_source = c.source;
        let error = if refused {
            io::Error::other(sntp::KissOfDeath)
        } else {
            ErrorKind::TimedOut.into()
        };
        c.receive(start, start, Err(error));
        let until = start + Duration::from_secs(if refused { HOUR } else { 30 });
        let quiet = |_| panic!("unexpected query during backoff");
        c.poll_with(start, None, || start, quiet);
        c.poll_with(start, Some(lease.clone()), || start, quiet);
        assert_eq!(c.status().name(), "checking");
        for at in [
            start + Duration::from_secs(INTERVAL),
            until - Duration::from_secs(1),
        ] {
            c.poll_with(start, Some(lease.clone()), || at, quiet);
            assert_eq!(c.status().name(), "unavailable");
            assert_eq!(c.error(), Some("retry_wait"));
            assert_eq!(c.source_name(), None);
        }
        let (tx, result) = mpsc::channel();
        c.poll_with(
            start,
            Some(lease),
            || until,
            |source| {
                assert_eq!(source, failed_source);
                Ok(Worker {
                    active: Some(Arc::new(())),
                    result,
                })
            },
        );
        assert!(c.worker.is_some());
        assert_eq!(c.status().name(), "checking");
        assert_eq!(c.error(), None);
        drop(tx);
    }
}

#[test]
fn stalled_public_lookup_stops_checking_without_spawning_a_second_resolver() {
    let start = Instant::now();
    let mut client = client_on(ROUTER, None);
    let network = || Some(network(ROUTER, None));
    let (tx, result) = mpsc::channel();
    let token = Arc::new(());
    let weak = Arc::downgrade(&token);
    client.poll_with(
        start,
        network(),
        || start,
        |source| {
            assert_eq!(source, Source::Public);
            Ok(Worker {
                active: Some(token),
                result,
            })
        },
    );
    let quiet = |_| panic!("concurrent resolver or premature retry");
    let limit = start + Duration::from_secs(16);
    client.poll_with(start, network(), || limit - Duration::from_secs(1), quiet);
    assert_eq!(client.status(), Status::Checking);
    assert!(weak.upgrade().is_some());
    client.poll_with(start, network(), || limit, quiet);
    assert_eq!(client.status(), Status::Unavailable);
    assert_eq!(client.error(), Some("public_timeout"));
    assert!(weak.upgrade().is_none());
    let retry = limit + Duration::from_secs(30);
    client.poll_with(start, network(), || retry, quiet);
    tx.send(attempt(PUBLIC, Ok((retry, 1_797_336_000_000))))
        .unwrap();
    let (next, result) = mpsc::channel();
    client.poll_with(
        start,
        network(),
        || retry,
        |source| {
            assert_eq!(source, Source::Public);
            Ok(Worker {
                active: Some(Arc::new(())),
                result,
            })
        },
    );
    assert!(client.first.is_none());
    assert!(client.worker.is_some());
    assert_eq!(client.status(), Status::Checking);
    assert_eq!(client.error(), None);
    drop(next);
}

#[test]
fn late_dns_timeout_does_not_penalize_but_refusal_still_blocks() {
    for refusal in [false, true] {
        let start = Instant::now();
        let mut client = client_on(ROUTER, None);
        let (tx, result) = mpsc::channel();
        client.worker = Some(Worker {
            active: Some(Arc::new(())),
            result,
        });
        let moved = || Some(network(ROUTER_B, None));
        client.poll(start, moved());
        assert!(client.cancelled_public.as_ref().unwrap().active.is_none());
        let error = if refusal {
            io::Error::other(sntp::KissOfDeath)
        } else {
            ErrorKind::TimedOut.into()
        };
        tx.send(attempt(PUBLIC, Err(error))).unwrap();
        assert!(client.poll(start, moved()).is_none());
        assert!(client.cancelled_public.is_none());
        assert!(client.worker.is_none());
        let next = client.due.unwrap();
        assert_eq!(client.select(next), (!refusal).then_some(Source::Public));
        // Neither the return to A nor temporarily disabling the setting
        // should let the client bypass a refusal.
        client.poll(start, None);
        client.poll(start, Some(network(ROUTER, None)));
        assert_eq!(
            client.select(client.due.unwrap()),
            (!refusal).then_some(Source::Public)
        );
    }
}

#[test]
fn resolver_rewrite_cannot_mix_networks_or_require_dns_for_a_lan_server() {
    use crate::supervisor::shutdown::fixture;
    use std::fs;
    fixture("resolver-roam", |_, dir| {
        let path = dir.join("resolv.conf");
        let read =
            |local: Option<Ipv4Addr>| Network::read(local.into_iter().collect(), &path, Vec::new());
        let mut client = client_on(ROUTER, None);
        let now = Instant::now();
        client.receive(now, now, Ok((now, 1000)));
        fs::write(
            &path,
            " # updated\n nameserver\t192.168.1.1 ; wlan0\nnameserver 192.168.1.1\n",
        )
        .unwrap();
        client.poll(now, read(None));
        assert!(client.first.is_some());
        // OEM rewrite first clears the file. The previous address may
        // return verbatim, but must start a new pair.
        fs::write(&path, "").unwrap();
        client.poll(now, read(None));
        assert!(client.first.is_none());
        assert_eq!(client.status(), Status::Off);
        for invalid in [
            "nameserver bad",
            "nameserver 0.0.0.0",
            "nameserver ::",
            "search lan",
        ] {
            fs::write(&path, invalid).unwrap();
            assert!(read(None).is_none());
        }
        let mut lan = Client {
            network: read(Some(ROUTER)),
            ..Client::default()
        };
        assert_eq!(lan.select(now), Some(Source::Dhcp(ROUTER)));
        lan.source = Source::Dhcp(ROUTER);
        lan.receive(now, now, Err(ErrorKind::TimedOut.into()));
        assert_eq!(lan.select(lan.due.unwrap()), None);
        fs::write(&path, "nameserver 192.168.2.1\nnameserver 2001:db8::1\n").unwrap();
        let b = read(None).unwrap();
        assert_eq!(
            b.dns,
            vec![
                ROUTER_B.into(),
                "2001:db8::1".parse::<std::net::IpAddr>().unwrap()
            ]
        );
        client.poll(now, Some(b));
        assert_eq!(client.select(now), None);
        assert_eq!(client.select(client.due.unwrap()), Some(Source::Public));
        fs::write(&path, "nameserver 192.168.1.1\n").unwrap();
        client.poll(now, read(None));
        assert!(client.network == Some(network(ROUTER, None)));
        assert!(client.worker.is_none());
        fs::write(
            &path,
            format!("nameserver 192.168.1.1\n{}", " ".repeat(4096)),
        )
        .unwrap();
        assert!(read(None).is_none());
        fs::remove_file(&path).unwrap();
        assert!(read(None).is_none());
    });
}

#[test]
fn refusal_from_a_private_server_applies_to_that_server_even_after_return() {
    for late in [true, false] {
        let start = Instant::now();
        let mut client = client_on(ROUTER, Some(ROUTER));
        client.source = Source::Dhcp(ROUTER);
        let (tx, result) = mpsc::channel();
        client.worker = Some(Worker {
            active: Some(Arc::new(())),
            result,
        });
        tx.send(attempt(ROUTER, Err(io::Error::other(sntp::KissOfDeath))))
            .unwrap();
        if !late {
            client.poll(start, Some(network(ROUTER, Some(ROUTER))));
        }
        client.poll(start, Some(network(ROUTER_B, Some(ROUTER_B))));
        let due = client.due.unwrap();
        assert_eq!(client.select(due), Some(Source::Dhcp(ROUTER_B)));
        client.poll(start, Some(network(ROUTER, Some(ROUTER))));
        assert_eq!(client.select(client.due.unwrap()), Some(Source::Public));
        assert_eq!(
            client.select(client.dhcp[&ROUTER].until.unwrap()),
            Some(Source::Dhcp(ROUTER))
        );
    }
}

#[test]
fn returning_to_a_broken_resolver_keeps_its_own_backoff() {
    let now = Instant::now();
    let mut client = client_on(ROUTER, None);
    client.receive(now, now, Err(ErrorKind::TimedOut.into()));
    client.receive(now, now, Err(ErrorKind::TimedOut.into()));
    client.poll(now, Some(network(ROUTER_B, None)));
    assert_eq!(client.select(client.due.unwrap()), Some(Source::Public));
    client.poll(now, Some(network(ROUTER, None)));
    assert_eq!(client.select(client.due.unwrap()), None);
    assert_eq!(
        client.select(now + Duration::from_secs(60)),
        Some(Source::Public)
    );
}

#[test]
fn dhcp_failover_visits_the_whole_lease_before_retrying_early_servers() {
    let now = Instant::now();
    let servers: Vec<_> = (1..=15).map(|i| Ipv4Addr::new(192, 168, 1, i)).collect();
    let mut client = client_on(ROUTER, None);
    client.network.as_mut().unwrap().local = servers.clone();
    let mut at = now;
    for ip in servers {
        assert_eq!(client.select(at), Some(Source::Dhcp(ip)));
        client.source = Source::Dhcp(ip);
        client.receive(now, at, Ok((at, 1_000)));
        at = client.due.unwrap();
        assert_eq!(client.select(at), Some(Source::Dhcp(ip)));
        client.receive(now, at, Err(ErrorKind::TimedOut.into()));
        assert!(client.first.is_none());
        at = client.due.unwrap();
    }
    assert!(client.dhcp[&ROUTER].ready(at));
    assert_eq!(client.select(at), Some(Source::Public));
    client.source = Source::Public;
    client.schedule(Status::Synced, at);
    assert_eq!(
        client.select(client.due.unwrap()),
        Some(Source::Dhcp(ROUTER))
    );
}

#[test]
fn dhcp_without_dns_finishes_on_the_second_host_and_returns_to_first_next_hour() {
    let now = Instant::now();
    let mut lease = network(ROUTER, Some(ROUTER));
    lease.local.push(ROUTER_B);
    lease.dns.clear();
    let mut client = Client {
        network: Some(lease),
        ..Default::default()
    };
    client.source = client.select(now).unwrap();
    assert_eq!(client.source, Source::Dhcp(ROUTER));
    client.receive(now, now, Err(ErrorKind::TimedOut.into()));
    let at = client.due.unwrap();
    client.source = client.select(at).unwrap();
    assert_eq!(client.source, Source::Dhcp(ROUTER_B));
    let ms = 1_797_336_000_000;
    assert!(client.receive(now, at, Ok((at, ms))).is_none());
    let second = client.due.unwrap();
    assert!(client.dhcp[&ROUTER].ready(second));
    assert_eq!(client.select(second), Some(Source::Dhcp(ROUTER_B)));
    let next = ms + INTERVAL * 1000;
    assert_eq!(
        client.receive(now, second, Ok((second, next))).unwrap().ms,
        next
    );
    client.schedule(Status::Synced, second);
    assert_eq!(
        client.select(client.due.unwrap()),
        Some(Source::Dhcp(ROUTER))
    );
    assert!(client.public_retry.is_empty());
}

#[test]
fn changing_only_the_order_of_dhcp_hosts_discards_the_incomplete_pair() {
    let start = Instant::now();
    let mut lease = network(ROUTER, Some(ROUTER));
    lease.local.push(ROUTER_B);
    let mut client = Client {
        source: Source::Dhcp(ROUTER),
        network: Some(lease.clone()),
        ..Default::default()
    };
    client.receive(start, start, Ok((start, 1_000)));
    assert!(client.first.is_some());
    lease.local.reverse();
    assert!(client.poll(start, Some(lease)).is_none());
    assert!(client.first.is_none());
    assert_eq!(
        client.select(client.due.unwrap()),
        Some(Source::Dhcp(ROUTER_B))
    );
}

#[test]
fn public_retry_walks_only_current_public_answers_even_if_dns_reorders_them() {
    let a = Ipv4Addr::new(8, 8, 4, 4);
    let b = PUBLIC;
    let c = Ipv4Addr::new(9, 9, 9, 9);
    let pick = |ips: &[Ipv4Addr], previous| {
        public_server(
            ips.iter().map(|&ip| SocketAddr::from((ip, 123))),
            previous,
            false,
        )
    };
    assert_eq!(pick(&[ROUTER, b, a, c], None), Some(b));
    assert_eq!(pick(&[ROUTER, b, a, b, c], Some(b)), Some(c));
    assert_eq!(pick(&[c, b, a], Some(c)), Some(a));
    assert_eq!(pick(&[b, c], Some(a)), Some(b));
    assert_eq!(pick(&[b, b], Some(b)), Some(b));
    assert_eq!(pick(&[ROUTER], Some(b)), None);
}

#[test]
fn failed_public_endpoint_is_skipped_only_after_backoff_and_for_this_network() {
    let start = Instant::now();
    for (server, error, expected) in [
        (None, ErrorKind::Other, "dns"),
        (None, ErrorKind::AddrNotAvailable, "no_public_ipv4"),
        (Some(PUBLIC), ErrorKind::WouldBlock, "udp_timeout"),
        (Some(PUBLIC), ErrorKind::TimedOut, "udp_timeout"),
        (Some(PUBLIC), ErrorKind::ConnectionRefused, "udp_refused"),
        (Some(PUBLIC), ErrorKind::InvalidData, "invalid_reply"),
    ] {
        let mut client = client_on(ROUTER, None);
        let (tx, result) = mpsc::channel();
        tx.send(Attempt {
            server,
            reply: Err(error.into()),
        })
        .unwrap();
        client.worker = Some(Worker {
            active: Some(Arc::new(())),
            result,
        });
        client.poll_with(
            start,
            Some(network(ROUTER, None)),
            || start,
            |_| unreachable!(),
        );
        assert_eq!(client.last_public, server);
        assert_eq!(client.error(), Some(expected));
        assert_eq!(client.source_name(), Some("public"));
        assert_eq!(client.select(start + Duration::from_secs(29)), None);
        assert_eq!(
            client.select(start + Duration::from_secs(30)),
            Some(Source::Public)
        );
        client.poll(start, Some(network(ROUTER_B, None)));
        assert_eq!(client.last_public, None);
        assert_eq!(client.source_name(), None);
        assert_eq!(client.error(), None);
    }
}

#[test]
fn public_hosts_fall_through_to_the_next_operator() {
    use std::cell::RefCell;
    let cloudflare = Ipv4Addr::new(162, 159, 200, 1);
    let pool = Ipv4Addr::new(51, 15, 21, 197);
    let token = Arc::new(());
    let active = Arc::downgrade(&token);
    let answers = |ip: Ipv4Addr| Ok(vec![SocketAddr::from((ip, 123))]);
    let asked = RefCell::new(Vec::new());

    // Cloudflare drops UDP, the pool answers: the sample comes from the pool.
    let attempt = query_public(
        &super::PUBLIC,
        false,
        None,
        &active,
        |name| match name {
            "time.cloudflare.com" => answers(cloudflare),
            "pool.ntp.org" => answers(pool),
            _ => panic!("asked {name} after an answer"),
        },
        |addr| {
            asked.borrow_mut().push(*addr.ip());
            if *addr.ip() == cloudflare {
                Err(ErrorKind::TimedOut.into())
            } else {
                Ok((Instant::now(), 1))
            }
        },
    );
    assert_eq!(attempt.server, Some(pool));
    assert!(attempt.reply.is_ok());
    assert_eq!(*asked.borrow(), [cloudflare, pool]);

    // Without DNS the fixed anycast address is still tried.
    asked.borrow_mut().clear();
    let attempt = query_public(
        &super::PUBLIC,
        false,
        None,
        &active,
        |_| Err(ErrorKind::TimedOut.into()),
        |addr| {
            asked.borrow_mut().push(*addr.ip());
            Ok((Instant::now(), 1))
        },
    );
    assert_eq!(attempt.server, Some(Ipv4Addr::new(162, 159, 200, 123)));
    assert!(attempt.reply.is_ok());
    assert_eq!(asked.borrow().len(), 1);

    // A server's refusal stops the walk so its rate limit applies.
    asked.borrow_mut().clear();
    let attempt = query_public(
        &super::PUBLIC,
        false,
        None,
        &active,
        |_| answers(cloudflare),
        |addr| {
            asked.borrow_mut().push(*addr.ip());
            Err(io::Error::other(sntp::KissOfDeath))
        },
    );
    assert!(attempt.reply.is_err_and(|e| sntp::refused(&e)));
    assert_eq!(*asked.borrow(), [cloudflare]);

    // A cancelled worker sends nothing.
    drop(token);
    let attempt = query_public(
        &super::PUBLIC,
        false,
        None,
        &active,
        |_| answers(cloudflare),
        |_| panic!("sent after cancellation"),
    );
    assert_eq!(attempt.server, None);
    assert!(attempt
        .reply
        .is_err_and(|e| e.kind() == ErrorKind::Interrupted));
}

#[test]
fn the_panel_shows_the_public_servers_the_station_asks() {
    let names = super::PUBLIC.map(|h| match h {
        Host::Name(name) => name.into_owned(),
        Host::Fixed(ip) => ip.to_string(),
    });
    assert_eq!(names, air_offsets::time::PUBLIC);
}

#[test]
fn custom_servers_replace_dhcp_and_public_and_may_be_local() {
    let lan = Ipv4Addr::new(192, 168, 1, 9);
    let now = Instant::now();
    let mut client = client_on(ROUTER, Some(Ipv4Addr::new(192, 168, 1, 1)));
    client.network.as_mut().unwrap().servers = vec!["ntp.lan".into()];
    assert_eq!(client.select(now), Some(Source::Public));
    // A fixed address needs no resolver; a name does.
    let mut fixed = network(ROUTER, None);
    fixed.dns.clear();
    fixed.servers = vec!["10.0.0.5".into()];
    client.network = Some(fixed.clone());
    assert_eq!(client.select(now), Some(Source::Public));
    fixed.servers = vec!["ntp.lan".into()];
    client.network = Some(fixed);
    assert_eq!(client.select(now), None);

    let token = Arc::new(());
    let active = Arc::downgrade(&token);
    let hosts = custom_hosts(&["ntp.lan".into(), "10.0.0.5".into()]);
    let attempt = query_public(
        &hosts,
        true,
        None,
        &active,
        |name| {
            assert_eq!(name, "ntp.lan");
            Ok(vec![SocketAddr::from((lan, 123))])
        },
        |addr| {
            assert_eq!(*addr.ip(), lan);
            Ok((Instant::now(), 1))
        },
    );
    assert_eq!(attempt.server, Some(lan));
    // The public list never accepts a local answer.
    let answer = || std::iter::once(SocketAddr::from((lan, 123)));
    assert_eq!(public_server(answer(), None, false), None);
    assert_eq!(public_server(answer(), None, true), Some(lan));
}
