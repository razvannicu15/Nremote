//! Waking a PC that sleeps, from inside its own network.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use anyhow::{Result, bail};

fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let v: Vec<u8> = s.split(':').map(|x| u8::from_str_radix(x, 16)).collect::<Result<_, _>>().ok()?;
    v.try_into().ok()
}

/// Wake-on-LAN packet for each address, to the whole local network.
pub fn wake(macs: &[String]) -> Result<()> {
    let probe = UdpSocket::bind("0.0.0.0:0")?;
    let own = probe.connect("1.1.1.1:53").and_then(|_| probe.local_addr()).ok().map(|a| a.ip());
    let mut to = vec![Ipv4Addr::BROADCAST];
    if let Some(IpAddr::V4(ip)) = own {
        let o = ip.octets();
        to.push(Ipv4Addr::new(o[0], o[1], o[2], 255));
    }
    let s = UdpSocket::bind((own.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED)), 0))?;
    s.set_broadcast(true)?;
    let mut sent = 0;
    for m in macs.iter().take(32).filter_map(|m| parse_mac(m)) {
        let mut p = vec![0xFF; 6];
        (0..16).for_each(|_| p.extend_from_slice(&m));
        for _ in 0..3 {
            sent += to.iter().filter(|a| s.send_to(&p, (**a, 9)).is_ok()).count();
        }
    }
    if sent == 0 {
        bail!("nothing sent");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn mac() {
        assert_eq!(super::parse_mac("01:23:45:67:89:AB"), Some([1, 0x23, 0x45, 0x67, 0x89, 0xAB]));
        assert!(super::parse_mac("x").is_none());
    }
}
