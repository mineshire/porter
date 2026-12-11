use std::net::{IpAddr, Ipv6Addr, SocketAddr};

const SIGNATURE: [u8; 12] = [0x0D, 0x0A, 0x0D, 0x0A, 0x00, 0x0D, 0x0A, 0x51, 0x55, 0x49, 0x54, 0x0A];

pub fn v2(source: SocketAddr, destination: SocketAddr) -> Vec<u8> {
    let mut out = Vec::with_capacity(52);
    out.extend_from_slice(&SIGNATURE);
    out.push(0x21);
    match (source.ip(), destination.ip()) {
        (IpAddr::V4(from), IpAddr::V4(to)) => {
            out.push(0x11);
            out.extend_from_slice(&12u16.to_be_bytes());
            out.extend_from_slice(&from.octets());
            out.extend_from_slice(&to.octets());
        }
        (from, to) => {
            out.push(0x21);
            out.extend_from_slice(&36u16.to_be_bytes());
            out.extend_from_slice(&six(from).octets());
            out.extend_from_slice(&six(to).octets());
        }
    }
    out.extend_from_slice(&source.port().to_be_bytes());
    out.extend_from_slice(&destination.port().to_be_bytes());
    out
}

fn six(ip: IpAddr) -> Ipv6Addr {
    match ip {
        IpAddr::V4(ip) => ip.to_ipv6_mapped(),
        IpAddr::V6(ip) => ip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_player_address_for_ipv4() {
        let header = v2("203.0.113.9:51000".parse().unwrap(), "10.0.0.2:25565".parse().unwrap());
        assert_eq!(header.len(), 28);
        assert_eq!(&header[..12], &SIGNATURE);
        assert_eq!(&header[16..20], &[203, 0, 113, 9]);
        assert_eq!(&header[24..26], &51000u16.to_be_bytes());
    }

    #[test]
    fn mixed_families_fall_back_to_ipv6() {
        let header = v2("[2001:db8::1]:4000".parse().unwrap(), "10.0.0.2:25565".parse().unwrap());
        assert_eq!(header.len(), 52);
        assert_eq!(header[13], 0x21);
    }
}
