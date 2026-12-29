//! the one hash that is not for security: RapidhashNano by Nicolas De Carli, after
//! rapidhash.h of github.com/Nicoshev/rapidhash at 1ae7842, for input that is whole words
//! of 64 bits. chosen by measurement over two rounds of the splitmix64 mixer and over
//! XXH3-64: see benches/mixers.rs

const SECRET: [u64; 8] = [
    0x2d35_8dcc_aa6c_78a5,
    0x8bb8_4b93_962e_acc9,
    0x4b33_a62e_d433_d4a3,
    0x4d5a_2da5_1de1_aa47,
    0xa076_1d64_78bd_642f,
    0xe703_7ed1_a0b4_28db,
    0x90ed_1765_281c_388c,
    0xaaaa_aaaa_aaaa_aaaa,
];

/// low and high half of the product
fn product(a: u64, b: u64) -> (u64, u64) {
    let product = u128::from(a) * u128::from(b);
    (product as u64, (product >> 64) as u64)
}

fn fold(a: u64, b: u64) -> u64 {
    let (low, high) = product(a, b);
    low ^ high
}

/// RapidhashNano of the bytes of `words`, least byte of each first, with `seed`
#[inline]
pub(crate) fn hash(words: &[u64], seed: u64) -> u64 {
    Seed::new(seed).hash(words)
}

/// a seed, with the step that every hash begins with done
#[derive(Clone, Copy)]
pub(crate) struct Seed(u64);

impl Seed {
    pub(crate) fn new(seed: u64) -> Seed {
        Seed(seed ^ fold(seed ^ SECRET[2], SECRET[1]))
    }

    #[inline]
    pub(crate) fn hash(self, words: &[u64]) -> u64 {
        let mut seed = self.0;
        let (a, b, left) = match words {
            [] => (0, 0, 0),
            [word] => (*word, *word, 8),
            [a, b] => (*a, *b, 16),
            [.., a, b] => {
                let mut rest = words;
                if rest.len() > 6 {
                    let (mut second, mut third) = (seed, seed);
                    while rest.len() > 6 {
                        seed = fold(rest[0] ^ SECRET[0], rest[1] ^ seed);
                        second = fold(rest[2] ^ SECRET[1], rest[3] ^ second);
                        third = fold(rest[4] ^ SECRET[2], rest[5] ^ third);
                        rest = &rest[6..];
                    }
                    seed ^= second ^ third;
                }
                if rest.len() > 2 {
                    seed = fold(rest[0] ^ SECRET[2], rest[1] ^ seed);
                }
                if rest.len() > 4 {
                    seed = fold(rest[2] ^ SECRET[2], rest[3] ^ seed);
                }
                let left = 8 * rest.len() as u64;
                (*a ^ left, *b, left)
            }
        };
        if (1..=2).contains(&words.len()) {
            seed ^= left;
        }
        let (low, high) = product(a ^ SECRET[1], b ^ seed);
        fold(low ^ SECRET[7], high ^ SECRET[1] ^ left)
    }
}

#[cfg(test)]
mod tests {
    use super::hash;

    /// what the C code gives with seed 0x5eed for 0 to 13 words, word `i` being `i + 1`
    /// times 0x9e3779b97f4a7c15: every path through it, and its loop once and twice
    #[test]
    fn gives_what_the_reference_gives() {
        let reference: [u64; 14] = [
            0x106d33a10d30d8b6,
            0xce27614e2ff3e514,
            0xc3c1ab9a7fb7a1ae,
            0xdfa4a6e46ea6b61f,
            0x390de1433ac5a3f6,
            0x422ac47c37be42ab,
            0x77fdab8cf49003e0,
            0xa4eb6de6b29710f4,
            0xa3e5b4ad10409571,
            0xd71d0148440a7597,
            0x1ccfdf037497e9de,
            0x82af8cb8678d883e,
            0x5c3f5f3c358f04fe,
            0xa6b32b773c7c9be2,
        ];
        let words: Vec<u64> = (1..=13u64)
            .map(|word| word.wrapping_mul(0x9e37_79b9_7f4a_7c15))
            .collect();
        for (count, out) in reference.iter().enumerate() {
            assert_eq!(hash(&words[..count], 0x5eed), *out, "{count} words");
        }
    }

    /// and for three words with other seeds, the case of a switch
    #[test]
    fn gives_what_the_reference_gives_for_the_key_of_a_switch() {
        let reference = [
            ([0, 0, 0], 0, 0xf02a79325f0cd6cb),
            ([1, 2, 3], 4, 0xbb07bb1be897fcec),
            ([u64::MAX; 3], u64::MAX, 0xba108d5ec3c75ca2),
            ([42, 0, 0], 7, 0x2415e21a68439349),
            ([0, 42, 0], 7, 0xddd12ab5c01bd699),
            ([0, 0, 42], 7, 0xfb9118cf35957a49),
        ];
        for (key, seed, out) in reference {
            assert_eq!(hash(&key, seed), out);
        }
    }
}
