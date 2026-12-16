//! Temporary CGS1 loopback relay for old adbd without reverse forwarding.
//! Both the test broker and the optional station API use loopback only.
#[path = "mqtt_usb/observe.rs"]
mod observe;
use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    thread,
    time::Duration,
};
fn pump(src: &mut TcpStream, dest: &mut TcpStream) -> io::Result<()> {
    let mut buf = [0; 4096];
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        dest.write_all(&buf[..n])?;
    }
}
fn bridge(mut client: TcpStream, usb: &TcpListener) -> io::Result<()> {
    let (mut host, _) = usb.accept()?;
    host.write_all(b"+")?;
    let mut send = host.try_clone()?;
    let mut read = client.try_clone()?;
    let worker = thread::spawn(move || {
        let _ = pump(&mut read, &mut send);
        let _ = send.shutdown(Shutdown::Both);
    });
    let _ = pump(&mut host, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = worker.join();
    Ok(())
}
fn main() -> io::Result<()> {
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(170));
        std::process::exit(1)
    });
    let mode = std::env::args().nth(1);
    if mode.as_deref() == Some("--observe") {
        return observe::run();
    }
    let mqtt = TcpListener::bind("127.0.0.1:18883")?;
    let usb = TcpListener::bind("127.0.0.1:18884")?;
    println!("READY");
    // Establish a real MQTT 3.1.1 session through the tunnel before any handoff.
    let test = thread::spawn(|| -> io::Result<()> {
        let mut s = TcpStream::connect("127.0.0.1:18883")?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        s.write_all(b"\x10\x10\0\x04MQTT\x04\x02\0\x0a\0\x04test")?;
        let mut ack = [0; 4];
        s.read_exact(&mut ack)?;
        assert_eq!(ack, [32, 2, 0, 0]);
        s.write_all(&[224, 0])
    });
    bridge(mqtt.accept()?.0, &usb)?;
    test.join().unwrap()?;
    println!("BROKER_OK");
    if mode.as_deref() == Some("--handshake") {
        return Ok(());
    }
    bridge(mqtt.accept()?.0, &usb)
}
