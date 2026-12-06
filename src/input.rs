use std::io;
use std::net::UdpSocket;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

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
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(BridgeEvent::Up)
            .unwrap_or_else(|| BridgeEvent::Invalid(text.to_string())),
        _ => BridgeEvent::Invalid(text.to_string()),
    }
}

/// A reader thread timestamps every datagram on arrival, so a slow frame
/// (cache redraw on the Pi can take ~1s) does not compress the gaps between
/// key events: poll() reports when each packet really arrived.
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
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut buf = [0_u8; 128];
            while let Ok((len, _)) = socket.recv_from(&mut buf) {
                if sender
                    .send((Instant::now(), parse_packet(&buf[..len])))
                    .is_err()
                {
                    break;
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
        self.receiver.try_iter().collect()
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
        // Arrival timestamps preserve the real gap between datagrams.
        let gap = events[1].0.duration_since(events[0].0);
        assert!(gap >= Duration::from_millis(25), "gap {gap:?}");
    }
}
