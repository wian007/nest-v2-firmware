// Does the router answer? One ARP request for the gateway on wlan0, as the stock software checks
// its link (nlclient runs "arping -D -c 1 -I wlan0 <gateway>"). The router does not answer ping
// (its firewall), but every router answers ARP. Used because an address on wlan0 is no proof of
// a link: an access point that drops a sleeping thermostat leaves the address in place
// (thermostat B, 9 December 2026: icon with bars, address on wlan0, unknown to the access point).
//
// A packet socket (AF_PACKET, SOCK_DGRAM: the kernel adds the Ethernet header), declared here by
// hand so that no crate is needed; the C library is linked anyway.
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const AF_PACKET: i32 = 17;
const SOCK_DGRAM: i32 = 2;
const SOCK_CLOEXEC: i32 = 0o2000000;
const ETH_P_ARP: u16 = 0x0806;
const SOL_SOCKET: i32 = 1;
const SO_RCVTIMEO: i32 = 20; // 32-bit ARM: struct timeval of two 32-bit longs

#[repr(C)]
struct SockaddrLl {
    family: u16,
    protocol: u16, // network order
    ifindex: i32,
    hatype: u16,
    pkttype: u8,
    halen: u8,
    addr: [u8; 8],
}
#[repr(C)]
struct Timeval {
    sec: std::ffi::c_long,
    usec: std::ffi::c_long,
}
extern "C" {
    fn socket(domain: i32, ty: i32, protocol: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn sendto(fd: i32, buf: *const u8, len: usize, flags: i32, addr: *const SockaddrLl, alen: u32) -> isize;
    fn recv(fd: i32, buf: *mut u8, len: usize, flags: i32) -> isize;
    fn setsockopt(fd: i32, level: i32, name: i32, val: *const Timeval, len: u32) -> i32;
    fn if_nametoindex(name: *const std::ffi::c_char) -> u32;
}

/// The default gateway on wlan0, from /proc/net/route.
pub fn gateway() -> Option<Ipv4Addr> {
    let text = std::fs::read_to_string("/proc/net/route").ok()?;
    let hex = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|f| f.len() > 2 && f[0] == "wlan0" && f[1] == "00000000")?[2].to_string();
    let v = u32::from_str_radix(&hex, 16).ok()?;
    Some(Ipv4Addr::from(v.to_le_bytes()))
}

fn mac() -> Option<[u8; 6]> {
    let s = std::fs::read_to_string("/sys/class/net/wlan0/address").ok()?;
    let b: Vec<u8> = s.trim().split(':').filter_map(|x| u8::from_str_radix(x, 16).ok()).collect();
    b.try_into().ok()
}

/// The ARP request: who has `gw`? tell `me` (`mac`).
pub fn request(mac: [u8; 6], me: Ipv4Addr, gw: Ipv4Addr) -> [u8; 28] {
    let mut p = [0u8; 28];
    p[0..2].copy_from_slice(&1u16.to_be_bytes()); // Ethernet
    p[2..4].copy_from_slice(&0x0800u16.to_be_bytes()); // IPv4
    p[4] = 6;
    p[5] = 4;
    p[6..8].copy_from_slice(&1u16.to_be_bytes()); // request
    p[8..14].copy_from_slice(&mac);
    p[14..18].copy_from_slice(&me.octets());
    p[24..28].copy_from_slice(&gw.octets());
    p
}
/// An ARP reply from `gw`?
pub fn is_reply_from(p: &[u8], gw: Ipv4Addr) -> bool {
    p.len() >= 28 && p[6..8] == 2u16.to_be_bytes() && p[14..18] == gw.octets()
}

/// True when the gateway answers an ARP request within `wait`; None when it could not be asked
/// (no gateway, no address, no socket).
pub fn gateway_answers(me: Ipv4Addr, wait: Duration) -> Option<bool> {
    let gw = gateway()?;
    let mac = mac()?;
    let name = std::ffi::CString::new("wlan0").ok()?;
    // SAFETY: plain C calls with buffers and structs that live through the calls
    unsafe {
        let ifindex = if_nametoindex(name.as_ptr()) as i32;
        if ifindex == 0 {
            return None;
        }
        let fd = socket(AF_PACKET, SOCK_DGRAM | SOCK_CLOEXEC, ETH_P_ARP.to_be() as i32);
        if fd < 0 {
            return None;
        }
        let tv = Timeval { sec: 0, usec: 250_000 };
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, std::mem::size_of::<Timeval>() as u32);
        let to = SockaddrLl { family: AF_PACKET as u16, protocol: ETH_P_ARP.to_be(), ifindex, hatype: 1, pkttype: 0, halen: 6, addr: [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0] };
        let req = request(mac, me, gw);
        let t0 = Instant::now();
        let mut answered = false;
        // up to three requests within the time (one may be lost while the chip wakes)
        let mut sent = 0;
        let mut next_send = t0;
        let mut buf = [0u8; 64];
        while t0.elapsed() < wait {
            if sent < 3 && Instant::now() >= next_send {
                sendto(fd, req.as_ptr(), req.len(), 0, &to, std::mem::size_of::<SockaddrLl>() as u32);
                sent += 1;
                next_send = Instant::now() + wait / 3;
            }
            let n = recv(fd, buf.as_mut_ptr(), buf.len(), 0);
            if n > 0 && is_reply_from(&buf[..n as usize], gw) {
                answered = true;
                break;
            }
        }
        close(fd);
        Some(answered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packets() {
        let me = Ipv4Addr::new(192, 168, 66, 151);
        let gw = Ipv4Addr::new(192, 168, 66, 254);
        let r = request([1, 2, 3, 4, 5, 6], me, gw);
        assert_eq!(&r[0..8], &[0, 1, 8, 0, 6, 4, 0, 1]);
        assert_eq!(&r[14..18], &[192, 168, 66, 151]);
        assert_eq!(&r[24..28], &[192, 168, 66, 254]);
        let mut reply = r;
        reply[6..8].copy_from_slice(&[0, 2]);
        reply[14..18].copy_from_slice(&gw.octets());
        assert!(is_reply_from(&reply, gw));
        assert!(!is_reply_from(&r, gw));
    }
}
