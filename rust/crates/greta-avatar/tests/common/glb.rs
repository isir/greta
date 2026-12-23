#![allow(dead_code)]
//! Reads a binary glTF, for the tests.

use serde_json::Value;

pub struct Glb {
    pub json: Value,
    pub data: Vec<u8>,
}

impl Glb {
    /// Its two chunks; what is wrong with the frame around them is an error of the test.
    pub fn read(file: &[u8]) -> Glb {
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&file[..4], b"glTF");
        assert_eq!(word(4), 2, "the version");
        assert_eq!(word(8), file.len(), "the length");
        let long = word(12);
        assert_eq!(&file[16..20], b"JSON");
        let json = serde_json::from_slice(&file[20..20 + long]).unwrap();
        let second = 20 + long;
        assert_eq!(second % 4, 0);
        assert_eq!(&file[second + 4..second + 8], b"BIN\0");
        let data = file[second + 8..].to_vec();
        assert_eq!(data.len(), word(second), "the length of the second chunk");
        assert_eq!(data.len() % 4, 0);
        Glb { json, data }
    }

    pub fn list(&self, name: &str) -> &[Value] {
        self.json[name]
            .as_array()
            .unwrap_or_else(|| panic!("no {name}"))
    }

    /// The bytes of a buffer view.
    pub fn view(&self, index: &Value) -> &[u8] {
        let view = &self.list("bufferViews")[number(index)];
        let from = number(&view["byteOffset"]);
        &self.data[from..from + number(&view["byteLength"])]
    }

    /// The numbers of an accessor, row by row, `N` in each.
    pub fn rows<const N: usize>(&self, index: &Value, kind: &str, component: u64) -> Vec<[u32; N]> {
        let accessor = &self.list("accessors")[number(index)];
        assert_eq!(accessor["type"], kind);
        assert_eq!(accessor["componentType"], component);
        let size = if component == BYTE { 1 } else { 4 };
        let raw = self.view(&accessor["bufferView"]);
        let rows: Vec<[u32; N]> = raw
            .chunks_exact(size * N)
            .map(|row| {
                std::array::from_fn(|i| match size {
                    1 => row[i].into(),
                    _ => u32::from_le_bytes(row[4 * i..4 * i + 4].try_into().unwrap()),
                })
            })
            .collect();
        assert_eq!(rows.len(), number(&accessor["count"]));
        rows
    }

    pub fn floats<const N: usize>(&self, index: &Value, kind: &str) -> Vec<[f32; N]> {
        let rows = self.rows::<N>(index, kind, FLOAT).into_iter();
        rows.map(|row| row.map(f32::from_bits)).collect()
    }
}

pub const BYTE: u64 = 5121;
pub const LONG: u64 = 5125;
pub const FLOAT: u64 = 5126;

pub fn number(value: &Value) -> usize {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{value} is no whole number")) as usize
}

/// Single precision, as Ogre's numbers are: the reader of the JSON is not exact in the last bit of a double.
pub fn numbers<const N: usize>(value: &Value) -> [f32; N] {
    let list = value.as_array().unwrap();
    assert_eq!(list.len(), N);
    std::array::from_fn(|i| list[i].as_f64().unwrap() as f32)
}
