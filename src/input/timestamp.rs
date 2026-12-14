use std::io;
use std::net::UdpSocket;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) struct SocketClock {
    last_sample: Option<(Instant, SystemTime)>,
}

impl SocketClock {
    pub(super) fn enable(socket: &UdpSocket) -> Option<Self> {
        let enabled: libc::c_int = 1;
        let rc = unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_TIMESTAMPNS,
                (&enabled as *const libc::c_int).cast(),
                std::mem::size_of_val(&enabled) as _,
            )
        };
        (rc == 0).then_some(Self { last_sample: None })
    }

    pub(super) fn recv(
        &mut self,
        socket: &UdpSocket,
        buf: &mut [u8],
    ) -> io::Result<(usize, Instant)> {
        // The aligned control buffer has room for a cmsghdr and a timespec.
        let mut control = [0usize; 16];
        let mut iov = libc::iovec {
            iov_base: buf.as_mut_ptr().cast(),
            iov_len: buf.len(),
        };
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = std::mem::size_of_val(&control) as _;
        let len = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut msg, 0) };
        if len < 0 {
            return Err(io::Error::last_os_error());
        }
        let read_at = Instant::now();
        let wall = SystemTime::now();
        let after = Instant::now();
        let stamp = unsafe {
            let header = libc::CMSG_FIRSTHDR(&msg);
            if header.is_null()
                || msg.msg_flags & libc::MSG_CTRUNC != 0
                || (*header).cmsg_level != libc::SOL_SOCKET
                || (*header).cmsg_type != libc::SCM_TIMESTAMPNS
                || (*header).cmsg_len
                    < libc::CMSG_LEN(std::mem::size_of::<libc::timespec>() as _) as _
                || (*header).cmsg_len as usize > msg.msg_controllen as usize
            {
                return Ok((len as usize, read_at));
            }
            libc::CMSG_DATA(header)
                .cast::<libc::timespec>()
                .read_unaligned()
        };
        // Socket timestamps use realtime. Reject a preempted clock sample
        // or a wall-clock step rather than shifting Morse gaps.
        let interval = after.duration_since(read_at);
        if interval > Duration::from_millis(1) || !(0..1_000_000_000).contains(&stamp.tv_nsec) {
            return Ok((len as usize, read_at));
        }
        let mono = read_at + interval / 2;
        if let Some((prev_mono, prev_wall)) = self.last_sample.replace((mono, wall)) {
            let stable = wall.duration_since(prev_wall).is_ok_and(|elapsed| {
                elapsed.abs_diff(mono.duration_since(prev_mono)) <= Duration::from_millis(5)
            });
            if !stable {
                return Ok((len as usize, read_at));
            }
        }
        let at = u64::try_from(stamp.tv_sec)
            .ok()
            .and_then(|seconds| {
                UNIX_EPOCH.checked_add(Duration::new(seconds, stamp.tv_nsec as u32))
            })
            .and_then(|time| wall.duration_since(time).ok())
            .and_then(|age| mono.checked_sub(age))
            .unwrap_or(read_at);
        Ok((len as usize, at.min(read_at)))
    }
}
