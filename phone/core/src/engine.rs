//! The words the desktop engine on a PC understands: only those the phone uses.
//! Numbers and kinds as in the engine's own message.proto.
use prost::{Enumeration, Message, Oneof};

macro_rules! words {
    ($($name:ident { $($body:tt)* })*) => { $(#[derive(Clone, PartialEq, Message)] pub struct $name { $($body)* })* };
}

words! {
    Msg {
        #[prost(oneof = "Say", tags = "5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 19, 25, 28")]
        pub say: Option<Say>,
    }
    TestDelay {
        #[prost(int64, tag = "1")] pub time: i64,
        #[prost(bool, tag = "2")] pub from_client: bool,
        #[prost(uint32, tag = "3")] pub last_delay: u32,
        #[prost(uint32, tag = "4")] pub target_bitrate: u32,
    }
    Hash {
        #[prost(string, tag = "1")] pub salt: String,
        #[prost(string, tag = "2")] pub challenge: String,
    }
    Decoding {
        #[prost(int32, tag = "1")] pub vp9: i32,
        #[prost(int32, tag = "4")] pub prefer: i32,
    }
    Options {
        #[prost(int32, tag = "1")] pub quality: i32,
        #[prost(int32, tag = "7")] pub no_audio: i32,
        #[prost(message, optional, tag = "10")] pub decoding: Option<Decoding>,
    }
    Login {
        #[prost(string, tag = "1")] pub username: String,
        #[prost(bytes = "vec", tag = "2")] pub password: Vec<u8>,
        #[prost(string, tag = "4")] pub my_id: String,
        #[prost(string, tag = "5")] pub my_name: String,
        #[prost(message, optional, tag = "6")] pub options: Option<Options>,
        #[prost(uint64, tag = "10")] pub session: u64,
        #[prost(string, tag = "11")] pub version: String,
        #[prost(string, tag = "13")] pub platform: String,
    }
    Display {
        #[prost(sint32, tag = "1")] pub x: i32,
        #[prost(sint32, tag = "2")] pub y: i32,
        #[prost(int32, tag = "3")] pub w: i32,
        #[prost(int32, tag = "4")] pub h: i32,
    }
    PeerInfo {
        #[prost(string, tag = "3")] pub platform: String,
        #[prost(message, repeated, tag = "4")] pub displays: Vec<Display>,
        #[prost(int32, tag = "5")] pub current: i32,
    }
    LoginAnswer {
        #[prost(oneof = "LoggedIn", tags = "1, 2")] pub how: Option<LoggedIn>,
    }
    Frame {
        #[prost(bytes = "vec", tag = "1")] pub data: Vec<u8>,
        #[prost(bool, tag = "2")] pub key: bool,
    }
    Frames {
        #[prost(message, repeated, tag = "1")] pub frames: Vec<Frame>,
    }
    Video {
        #[prost(message, optional, tag = "6")] pub vp9: Option<Frames>,
        #[prost(int32, tag = "14")] pub display: i32,
    }
    Mouse {
        #[prost(int32, tag = "1")] pub mask: i32,
        #[prost(sint32, tag = "2")] pub x: i32,
        #[prost(sint32, tag = "3")] pub y: i32,
    }
    Cursor {
        #[prost(uint64, tag = "1")] pub id: u64,
        #[prost(sint32, tag = "2")] pub hot_x: i32,
        #[prost(sint32, tag = "3")] pub hot_y: i32,
        #[prost(int32, tag = "4")] pub w: i32,
        #[prost(int32, tag = "5")] pub h: i32,
        #[prost(bytes = "vec", tag = "6")] pub colors: Vec<u8>,
    }
    Place {
        #[prost(sint32, tag = "1")] pub x: i32,
        #[prost(sint32, tag = "2")] pub y: i32,
    }
    Key {
        #[prost(bool, tag = "1")] pub down: bool,
        #[prost(bool, tag = "2")] pub press: bool,
        #[prost(oneof = "What", tags = "3, 4, 6")] pub what: Option<What>,
        #[prost(enumeration = "Control", repeated, tag = "8")] pub modifiers: Vec<i32>,
        #[prost(int32, tag = "9")] pub mode: i32,
    }
    Clip {
        #[prost(bool, tag = "1")] pub compress: bool,
        #[prost(bytes = "vec", tag = "2")] pub content: Vec<u8>,
        #[prost(int32, tag = "5")] pub format: i32,
    }
    Clips {
        #[prost(message, repeated, tag = "1")] pub clips: Vec<Clip>,
    }
    Switch {
        #[prost(int32, tag = "1")] pub display: i32,
        #[prost(sint32, tag = "2")] pub x: i32,
        #[prost(sint32, tag = "3")] pub y: i32,
        #[prost(int32, tag = "4")] pub w: i32,
        #[prost(int32, tag = "5")] pub h: i32,
    }
    Capture {
        #[prost(int32, repeated, tag = "3")] pub set: Vec<i32>,
    }
    Misc {
        #[prost(oneof = "Other", tags = "5, 7, 9, 14, 30, 31")] pub other: Option<Other>,
    }
}

#[derive(Clone, PartialEq, Oneof)]
pub enum Say {
    #[prost(message, tag = "5")] TestDelay(TestDelay),
    #[prost(message, tag = "6")] Video(Video),
    #[prost(message, tag = "7")] Login(Login),
    #[prost(message, tag = "8")] LoginAnswer(LoginAnswer),
    #[prost(message, tag = "9")] Hash(Hash),
    #[prost(message, tag = "10")] Mouse(Mouse),
    #[prost(message, tag = "12")] Cursor(Cursor),
    #[prost(message, tag = "13")] Place(Place),
    #[prost(uint64, tag = "14")] CursorId(u64),
    #[prost(message, tag = "15")] Key(Key),
    #[prost(message, tag = "16")] Clip(Clip),
    #[prost(message, tag = "19")] Misc(Misc),
    #[prost(message, tag = "25")] PeerInfo(PeerInfo),
    #[prost(message, tag = "28")] Clips(Clips),
}

#[derive(Clone, PartialEq, Oneof)]
pub enum LoggedIn {
    #[prost(string, tag = "1")] Error(String),
    #[prost(message, tag = "2")] Yes(PeerInfo),
}

#[derive(Clone, PartialEq, Oneof)]
pub enum What {
    #[prost(enumeration = "Control", tag = "3")] Control(i32),
    /// The place of a key on the keyboard, in the PC's own numbers.
    #[prost(uint32, tag = "4")] Place(u32),
    #[prost(string, tag = "6")] Text(String),
}

#[derive(Clone, PartialEq, Oneof)]
pub enum Other {
    #[prost(message, tag = "5")] Switch(Switch),
    #[prost(message, tag = "7")] Options(Options),
    #[prost(string, tag = "9")] Closed(String),
    #[prost(bool, tag = "14")] Restart(bool),
    #[prost(message, tag = "30")] Capture(Capture),
    #[prost(int32, tag = "31")] Refresh(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Enumeration)]
#[repr(i32)]
pub enum Control {
    Unknown = 0,
    CapsLock = 3,
    NumLock = 63,
    CtrlAltDel = 100,
    LockScreen = 101,
}

impl From<Say> for Msg {
    fn from(s: Say) -> Self {
        Msg { say: Some(s) }
    }
}

impl From<Other> for Msg {
    fn from(o: Other) -> Self {
        Say::Misc(Misc { other: Some(o) }).into()
    }
}

/// With its length in front, as it goes over the wire.
pub fn pack(m: &Msg) -> Vec<u8> {
    let b = m.encode_to_vec();
    let n = b.len() as u32;
    let (size, head) = match n {
        0..=0x3f => (1, n << 2),
        0..=0x3fff => (2, n << 2 | 1),
        0..=0x3f_ffff => (3, n << 2 | 2),
        _ => (4, n << 2 | 3),
    };
    let mut out = Vec::with_capacity(size + b.len());
    out.extend_from_slice(&head.to_le_bytes()[..size]);
    out.extend_from_slice(&b);
    out
}

/// A key's number on a PC, from Linux's (and Android's) number for the same key.
pub fn place(code: u32, windows: bool) -> u32 {
    if !windows {
        return code + 8;
    }
    match code {
        96 => 0xe01c, 97 => 0xe01d, 98 => 0xe035, 99 => 0xe037, 100 => 0xe038,
        102 => 0xe047, 103 => 0xe048, 104 => 0xe049, 105 => 0xe04b, 106 => 0xe04d,
        107 => 0xe04f, 108 => 0xe050, 109 => 0xe051, 110 => 0xe052, 111 => 0xe053,
        125 => 0xe05b, 126 => 0xe05c, 127 => 0xe05d,
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_keys() {
        for (n, head) in [(1usize, 1usize), (50, 1), (300, 2), (20_000, 3), (5_000_000, 4)] {
            let m: Msg = Say::Clip(Clip { compress: false, content: vec![7; n], format: 0 }).into();
            let b = pack(&m);
            assert_eq!((b[0] & 3) as usize + 1, head);
            assert_eq!(b.len() - head, m.encoded_len());
            assert_eq!(Msg::decode(&b[head..]).unwrap(), m);
        }
        // F2, Up, right Ctrl; and F2 on Linux.
        assert_eq!([place(60, true), place(103, true), place(97, true), place(60, false)], [60, 0xe048, 0xe01d, 68]);
    }
}
