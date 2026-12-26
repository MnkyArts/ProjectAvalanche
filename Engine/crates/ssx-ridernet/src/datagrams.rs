// PORT(choice): the socket binds an address the system picks (`0.0.0.0:0`) and is connected to the relay's address, so
// the operating system drops datagrams from any other sender before they reach the game; sends and receives never
// block the game's frame. The console bound 0.0.0.0:1000 (`[0x83837688]`, 0x8289FB6C) and took from any sender.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use ssx_ridernet_proto::bigworld::Datagrams;

const SKIPS: usize = 64;

#[derive(Debug, Default)]
pub struct UdpDatagrams {
    socket: Option<UdpSocket>,
    pub failed_sends: u64,
    pub failed_receives: u64,
    pub oversize: u64,
}

impl UdpDatagrams {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn local_addr(&self) -> Option<std::net::SocketAddr> {
        self.socket.as_ref()?.local_addr().ok()
    }
}

impl Datagrams for UdpDatagrams {
    fn open(&mut self, server: SocketAddrV4) -> Result<(), String> {
        self.close();
        let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        socket.connect(server).map_err(|e| e.to_string())?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        self.socket = Some(socket);
        Ok(())
    }

    fn send(&mut self, datagram: &[u8]) {
        let Some(socket) = self.socket.as_ref() else { return };
        match socket.send(datagram) {
            Ok(n) if n == datagram.len() => {}
            _ => self.failed_sends += 1,
        }
    }

    fn receive(&mut self, buffer: &mut [u8]) -> Option<usize> {
        let socket = self.socket.as_ref()?;
        let mut scratch = vec![0u8; buffer.len() + 1];
        for _ in 0..SKIPS {
            match socket.recv(&mut scratch) {
                Ok(n) if n <= buffer.len() => {
                    buffer[..n].copy_from_slice(&scratch[..n]);
                    return Some(n);
                }
                Ok(_) => self.oversize += 1,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
                Err(e) if e.kind() == ErrorKind::ConnectionRefused || e.kind() == ErrorKind::ConnectionReset => {
                    self.failed_receives += 1;
                }
                Err(_) => {
                    self.failed_receives += 1;
                    return None;
                }
            }
        }
        None
    }

    fn close(&mut self) {
        self.socket = None;
    }

    fn is_open(&self) -> bool {
        self.socket.is_some()
    }
}
