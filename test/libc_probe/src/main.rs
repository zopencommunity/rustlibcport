// Focused probe: libc::poll + nonblocking connect from Rust on z/OS.
use std::io::Write;
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::fd::AsRawFd;
use std::time::Duration;

fn main() {
    // A: poll POLLIN on a std TcpListener while a client connects
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().unwrap();
    let lfd = listener.as_raw_fd();
    let th = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        let mut c = TcpStream::connect(addr).expect("client connect");
        let _ = c.write_all(b"PING");
        std::thread::sleep(Duration::from_millis(300));
    });

    let mut fds = [libc::pollfd { fd: lfd, events: libc::POLLIN, revents: 0 }];
    println!("A: calling libc::poll on listener fd={} ...", lfd);
    let t0 = std::time::Instant::now();
    let n = unsafe { libc::poll(fds.as_mut_ptr(), 1, 8000) };
    println!("A: poll rc={} revents={:#x} took={:?}", n, fds[0].revents, t0.elapsed());
    if n == 1 && (fds[0].revents & libc::POLLIN) != 0 {
        let (s, _) = listener.accept().expect("accept");
        use std::io::Read;
        let mut s = s;
        let mut buf = [0u8; 8];
        let r = s.read(&mut buf).unwrap_or(0);
        println!("A: accepted + read {} bytes: {:?}", r, &buf[..r.min(4)]);
    }
    th.join().unwrap();
    println!("A_DONE");

    // B: nonblocking connect + poll POLLOUT
    let listener2 = TcpListener::bind("127.0.0.1:0").expect("bind2");
    let addr2 = listener2.local_addr().unwrap();
    let acc = std::thread::spawn(move || { let _ = listener2.accept(); });
    let c = TcpStream::connect(addr2).expect("connect2"); // blocking to get a pair
    c.set_nonblocking(true).expect("set_nonblocking");
    println!("B: nonblocking flag set OK on connected socket fd={}", c.as_raw_fd());
    // poll for WRITABILITY on the connected socket (should be immediately ready)
    let mut fds = [libc::pollfd { fd: c.as_raw_fd(), events: libc::POLLOUT, revents: 0 }];
    let n = unsafe { libc::poll(fds.as_mut_ptr(), 1, 3000) };
    println!("B: poll POLLOUT rc={} revents={:#x}", n, fds[0].revents);
    let _ = acc.join();
    println!("B_DONE");

    // C: socket2 nonblocking connect pattern (mimics tokio): socket + fcntl O_NONBLOCK + connect -> EINPROGRESS
    let listener3 = TcpListener::bind("127.0.0.1:0").expect("bind3");
    let addr3 = listener3.local_addr().unwrap();
    let acc3 = std::thread::spawn(move || { let _ = listener3.accept(); });
    match std::net::TcpStream::connect_timeout(&addr3, Duration::from_secs(3)) {
        Ok(_) => println!("C: connect_timeout OK"),
        Err(e) => println!("C: connect_timeout ERR: {}", e),
    }
    let _ = acc3.join();
    println!("C_DONE");

    // D: UDP poll
    let a = UdpSocket::bind("127.0.0.1:0").unwrap();
    let b = UdpSocket::bind("127.0.0.1:0").unwrap();
    let baddr = b.local_addr().unwrap();
    let thd = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let _ = a.send_to(b"U", &baddr);
    });
    let mut fds = [libc::pollfd { fd: b.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
    let n = unsafe { libc::poll(fds.as_mut_ptr(), 1, 5000) };
    println!("D: udp poll rc={} revents={:#x}", n, fds[0].revents);
    thd.join().unwrap();
    println!("D_DONE");
    println!("PROBE2_COMPLETE");
}
