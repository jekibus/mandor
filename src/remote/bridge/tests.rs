use std::os::unix::net::UnixStream;

use super::*;

/// Answers every connection with what it got, after the other side is done.
fn echo() -> String {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = door.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for mut stream in door.incoming().flatten() {
            thread::spawn(move || {
                let mut got = Vec::new();
                stream.read_to_end(&mut got).unwrap();
                let _ = stream.write_all(&got);
            });
        }
    });
    site
}

/// Both sides, with a pair of sockets instead of SSH. Returns where to connect for each site.
fn both(sites: &[&str], shared: &[String], allowed: fn(&TcpStream) -> bool) -> Vec<String> {
    let (there, here) = UnixStream::pair().unwrap();
    let mut doors = Vec::new();
    let mut places = Vec::new();
    for site in sites {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        places.push(door.local_addr().unwrap().to_string());
        doors.push((door, site.to_string()));
    }
    let output = there.try_clone().unwrap();
    thread::spawn(move || serve(doors, there, output, allowed));
    let (shared, output) = (shared.to_vec(), here.try_clone().unwrap());
    thread::spawn(move || connect(&shared, here, output));
    places
}

fn ask(place: &str, body: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(place).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut write = stream.try_clone().unwrap();
    let mut got = Vec::new();
    thread::scope(|s| {
        s.spawn(move || {
            let _ = write.write_all(body);
            let _ = write.shutdown(std::net::Shutdown::Write);
        });
        let _ = stream.read_to_end(&mut got);
    });
    got
}

#[test]
fn many_connections_at_once_stay_apart() {
    let site = echo();
    let place = &both(&[&site], std::slice::from_ref(&site), |_| true)[0];
    thread::scope(|s| {
        for i in 0..12u8 {
            s.spawn(move || {
                let body = vec![i; 300_000 + usize::from(i)];
                assert!(ask(place, &body) == body, "{i}");
            });
        }
    });
}

#[test]
fn only_shared_sites_and_allowed_programs() {
    let (site, other) = (echo(), echo());
    let shared = [site.clone()];
    let places = both(&[&site, &other], &shared, |_| true);
    assert_eq!(ask(&places[1], b"hi"), b"");
    // The one next to it still works.
    assert_eq!(ask(&places[0], b"hi"), b"hi");
    let places = both(&[&site], &shared, |_| false);
    assert_eq!(ask(&places[0], b"hi"), b"");
}

#[test]
fn reads_sites() {
    let sites = parse("http://10.0.0.5:8000/login, Shop.test:81 https://a.test 10.0.0.5:8000");
    assert_eq!(
        sites.unwrap(),
        ["10.0.0.5:8000", "shop.test:81", "a.test:443"]
    );
    assert!(parse("").unwrap().is_empty());
    for bad in [
        "10.0.0.5",
        "a:0",
        "a:x",
        ":80",
        "ftp://a:1",
        "a;b:80",
        "u@a:80",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert_eq!(port("10.0.0.5:8000"), port("10.0.0.5:8000"));
    assert!((20_000..30_000).contains(&port("a.test:443")));
}
