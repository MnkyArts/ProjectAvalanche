// PORT(choice): the client binds an address the system picks (`0.0.0.0:0`) and sends to and takes from the relay's
// address alone; the console bound 0.0.0.0:1000 (`[0x83837688]` = 0x3E8, 0x8289FB6C, unless the socket layer named
// another port) and took from any sender.

use std::net::SocketAddrV4;

pub trait Datagrams: Send + Sync {
    fn open(&mut self, server: SocketAddrV4) -> Result<(), String>;
    fn send(&mut self, datagram: &[u8]);
    fn receive(&mut self, buffer: &mut [u8]) -> Option<usize>;
    fn close(&mut self);
    fn is_open(&self) -> bool;
}

#[derive(Debug, Default)]
pub struct NoDatagrams;

impl Datagrams for NoDatagrams {
    fn open(&mut self, _server: SocketAddrV4) -> Result<(), String> {
        Err("no UDP channel in this game".into())
    }

    fn send(&mut self, _datagram: &[u8]) {}

    fn receive(&mut self, _buffer: &mut [u8]) -> Option<usize> {
        None
    }

    fn close(&mut self) {}

    fn is_open(&self) -> bool {
        false
    }
}

#[cfg(any(test, feature = "testkit"))]
#[derive(Debug, Default)]
pub struct ScriptedDatagrams {
    pub server: Option<SocketAddrV4>,
    pub sent: Vec<Vec<u8>>,
    pub incoming: std::collections::VecDeque<Vec<u8>>,
    pub opens: usize,
}

#[cfg(any(test, feature = "testkit"))]
impl Datagrams for ScriptedDatagrams {
    fn open(&mut self, server: SocketAddrV4) -> Result<(), String> {
        self.server = Some(server);
        self.opens += 1;
        Ok(())
    }

    fn send(&mut self, datagram: &[u8]) {
        if self.server.is_some() {
            self.sent.push(datagram.to_vec());
        }
    }

    fn receive(&mut self, buffer: &mut [u8]) -> Option<usize> {
        self.server?;
        loop {
            let datagram = self.incoming.pop_front()?;
            if datagram.len() <= buffer.len() {
                buffer[..datagram.len()].copy_from_slice(&datagram);
                return Some(datagram.len());
            }
        }
    }

    fn close(&mut self) {
        self.server = None;
    }

    fn is_open(&self) -> bool {
        self.server.is_some()
    }
}
