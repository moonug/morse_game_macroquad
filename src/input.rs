use std::io;
use std::net::UdpSocket;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

#[cfg(target_os = "linux")]
mod timestamp;

#[derive(Debug, Clone, PartialEq)]
pub enum BridgeEvent {
    Hello(String),
    Ping,
    Down,
    Up(f64),
    Invalid(String),
}

pub fn parse_packet(packet: &[u8]) -> BridgeEvent {
    let Ok(text) = std::str::from_utf8(packet) else {
        return BridgeEvent::Invalid("non-ASCII datagram".to_string());
    };
    let text = text.trim();
    let mut parts = text.split_whitespace();
    match (parts.next(), parts.next(), parts.next()) {
        (Some("HELLO"), Some(pin), None) => BridgeEvent::Hello(pin.to_string()),
        (Some("PING"), None, None) => BridgeEvent::Ping,
        (Some("DOWN"), None, None) => BridgeEvent::Down,
        (Some("UP"), Some(seconds), None) => seconds
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0 && *value <= 10.0)
            .map(BridgeEvent::Up)
            .unwrap_or_else(|| BridgeEvent::Invalid(text.to_string())),
        _ => BridgeEvent::Invalid(text.to_string()),
    }
}

/// A reader thread timestamps each datagram before the render loop polls
/// it. On Linux the socket supplies the timestamp before scheduling the
/// reader, so even a busy Pi preserves gaps between key events.
pub struct BridgeInput {
    receiver: mpsc::Receiver<(Instant, BridgeEvent)>,
    #[cfg(test)]
    local_addr: std::net::SocketAddr,
}

impl BridgeInput {
    pub fn bind(port: u16) -> io::Result<Self> {
        Self::bind_addr(&format!("127.0.0.1:{port}"))
    }

    pub fn bind_addr(addr: &str) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        #[cfg(test)]
        let local_addr = socket.local_addr()?;
        #[cfg(target_os = "linux")]
        let mut kernel_clock = timestamp::SocketClock::enable(&socket);
        // Bounded queue: a local flood cannot grow memory without limit
        // during a slow frame; excess events are dropped (the newest
        // keypress wins by arriving after the drop stops).
        let (sender, receiver) = mpsc::sync_channel(256);
        thread::spawn(move || {
            let mut buf = [0_u8; 128];
            let mut last = None;
            let mut recv_errors = 0u32;
            loop {
                #[cfg(target_os = "linux")]
                let result = match &mut kernel_clock {
                    Some(clock) => clock.recv(&socket, &mut buf),
                    None => socket.recv(&mut buf).map(|len| (len, Instant::now())),
                };
                #[cfg(not(target_os = "linux"))]
                let result = socket.recv(&mut buf).map(|len| (len, Instant::now()));
                let (len, at) = match result {
                    Ok(packet) => {
                        recv_errors = 0;
                        packet
                    }
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(err) => {
                        recv_errors += 1;
                        if recv_errors == 1 {
                            eprintln!("bridge input: recv error {err} (continuing)");
                        }
                        thread::sleep(std::time::Duration::from_millis(10));
                        continue;
                    }
                };
                let at = last.map_or(at, |prev: Instant| prev.max(at));
                last = Some(at);
                match sender.try_send((at, parse_packet(&buf[..len]))) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {}
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
            }
        });
        Ok(Self {
            receiver,
            #[cfg(test)]
            local_addr,
        })
    }

    #[cfg(test)]
    pub fn local_addr(&self) -> std::net::SocketAddr {
        self.local_addr
    }

    pub fn poll(&self) -> Vec<(Instant, BridgeEvent)> {
        // Cap per-frame processing: a queued flood drains over several
        // frames instead of one giant batch in a single handle pass.
        self.receiver.try_iter().take(64).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn parses_bridge_packets() {
        assert_eq!(parse_packet(b"HELLO 17"), BridgeEvent::Hello("17".into()));
        assert_eq!(parse_packet(b"PING"), BridgeEvent::Ping);
        assert_eq!(parse_packet(b"DOWN"), BridgeEvent::Down);
        assert_eq!(parse_packet(b"UP 0.1234"), BridgeEvent::Up(0.1234));
        assert!(matches!(parse_packet(b"UP nope"), BridgeEvent::Invalid(_)));
        assert!(matches!(parse_packet(b"UP NaN"), BridgeEvent::Invalid(_)));
        assert!(matches!(parse_packet(b"UP -1"), BridgeEvent::Invalid(_)));
        assert!(matches!(parse_packet(b"UP 11"), BridgeEvent::Invalid(_)));
        assert!(matches!(parse_packet(b"UP 1e308"), BridgeEvent::Invalid(_)));
        assert!(matches!(
            parse_packet(b"DOWN extra"),
            BridgeEvent::Invalid(_)
        ));
    }

    #[test]
    fn receives_udp_with_arrival_times() {
        let input = BridgeInput::bind_addr("127.0.0.1:0").unwrap();
        let addr = input.local_addr();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        sender.send_to(b"DOWN", addr).unwrap();
        thread::sleep(Duration::from_millis(30));
        sender.send_to(b"UP 0.25", addr).unwrap();

        let mut events = Vec::new();
        for _ in 0..100 {
            events.extend(input.poll());
            if events.len() == 2 {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].1, BridgeEvent::Down);
        assert_eq!(events[1].1, BridgeEvent::Up(0.25));
        assert!(events[1].0 <= Instant::now());
        // Arrival timestamps preserve the real gap between datagrams.
        let gap = events[1].0.duration_since(events[0].0);
        assert!(gap >= Duration::from_millis(25), "gap {gap:?}");
    }
}
