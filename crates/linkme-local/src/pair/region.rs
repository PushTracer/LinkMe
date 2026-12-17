//! A temporary outline on a synthetic sample, never device coordinates.
//! All four edges use thousandths of the exact displayed square.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region([u16; 4]);

impl Region {
    pub fn between(a: [u16; 2], b: [u16; 2]) -> Option<Self> {
        let [x, y] = a;
        let [u, v] = b;
        Self::ordered([x.min(u), y.min(v), x.max(u), y.max(v)])
    }
    fn ordered([x, y, right, bottom]: [u16; 4]) -> Option<Self> {
        (right <= 1000
            && bottom <= 1000
            && right.checked_sub(x)? >= 20
            && bottom.checked_sub(y)? >= 20)
            .then_some(Self([x, y, right, bottom]))
    }
    pub fn edges(self) -> [u16; 4] {
        self.0
    }
    pub(super) fn encode(self) -> [u8; 8] {
        let mut buf = [0; 8];
        for (i, value) in self.0.into_iter().enumerate() {
            buf[2 * i..2 * i + 2].copy_from_slice(&value.to_be_bytes());
        }
        buf
    }
    pub(super) fn decode(bytes: [u8; 8]) -> Option<Self> {
        Self::ordered(std::array::from_fn(|i| {
            u16::from_be_bytes([bytes[i * 2], bytes[i * 2 + 1]])
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_vectors_match_android_and_browser() {
        let cases = include_str!("../../../../test-v2/region-vectors.txt");
        assert_eq!(cases.lines().count(), 16);
        for line in cases.lines() {
            let parts: Vec<u16> = line
                .split_whitespace()
                .map(|v| v.parse().unwrap())
                .collect();
            let area = Region::between([parts[0], parts[1]], [parts[2], parts[3]]);
            match parts.len() {
                4 => assert!(area.is_none()),
                8 => {
                    let area = area.unwrap();
                    assert_eq!(area.edges().as_slice(), &parts[4..]);
                    assert_eq!(Region::decode(area.encode()), Some(area));
                }
                _ => panic!("bad region vector"),
            }
        }
    }
    #[test]
    fn wire_requires_order_size_and_range() {
        for bad in [
            [800, 750, 200, 300],
            [200, 750, 800, 300],
            [0, 0, 19, 1000],
            [0, 0, 1000, 19],
            [500, 500, 1001, 800],
            [500, 500, 800, 1001],
            [u16::MAX, 0, 1, 40],
            [0, 0, 1000, u16::MAX],
        ] {
            assert!(Region::decode(Region(bad).encode()).is_none());
        }
        assert!(Region::between([0, 0], [u16::MAX, 100]).is_none());
    }
}
