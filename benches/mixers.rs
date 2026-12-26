//! which mixer for which use, by speed and by quality: the evidence for what `src` has.
//! three uses: a next hop among equals from what a switch hashes of a packet, a word added
//! to the checksum of a node, and the next number of a random stream.
//!
//! `rapid` is RapidhashNano by Nicolas De Carli, after github.com/Nicoshev/rapidhash at
//! 1ae7842, and `xxh3` is XXH3-64 by Yann Collet, after github.com/Cyan4973/xxHash at
//! 2ec67ca, for a key of 24 bytes. both are checked here against outputs of that C code

// the one place that may read the wall clock
#![allow(clippy::disallowed_methods)]

use std::hint::black_box;
use std::time::Instant;

/// what a switch hashes: the two addresses of a packet, switch and port, and its entropy
/// value
type Key = [u64; 3];

/// key, seed, RapidhashNano, XXH3-64: from the C code
const REFERENCE: [(Key, u64, u64, u64); 8] = [
    ([0, 0, 0], 0, 0xf02a79325f0cd6cb, 0x743df94ee4c78a2a),
    ([1, 2, 3], 4, 0xbb07bb1be897fcec, 0xf23f478d3f6f35f2),
    (
        [0x0123456789abcdef, 0xfedcba9876543210, 0x0f1e2d3c4b5a6978],
        0,
        0x59e3bf5d716741ae,
        0x43ad0f6bda64d9e8,
    ),
    (
        [u64::MAX; 3],
        u64::MAX,
        0xba108d5ec3c75ca2,
        0x7e7a8a9e4c44e22a,
    ),
    (
        [0x0000000100000002, 0x0000000300000004, 5],
        0x9e3779b97f4a7c15,
        0xe0f3d9260a63c2a1,
        0xe7236bed9d7d536e,
    ),
    ([42, 0, 0], 7, 0x2415e21a68439349, 0x6a678e88d0aa5b56),
    ([0, 42, 0], 7, 0xddd12ab5c01bd699, 0x944bde35fd56cc52),
    ([0, 0, 42], 7, 0xfb9118cf35957a49, 0x67efffc2917a877b),
];

const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

fn splitmix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// a round of the splitmix64 mixer for each word
fn nested(key: Key, salt: u64) -> u64 {
    key.iter().fold(salt, |hash, word| splitmix(hash ^ word))
}

/// low and high half of a product of 128 bits
fn mum(a: u64, b: u64) -> (u64, u64) {
    let product = u128::from(a) * u128::from(b);
    (product as u64, (product >> 64) as u64)
}

fn fold(a: u64, b: u64) -> u64 {
    let (low, high) = mum(a, b);
    low ^ high
}

const RAPID: [u64; 8] = [
    0x2d358dccaa6c78a5,
    0x8bb84b93962eacc9,
    0x4b33a62ed433d4a3,
    0x4d5a2da51de1aa47,
    0xa0761d6478bd642f,
    0xe7037ed1a0b428db,
    0x90ed1765281c388c,
    0xaaaaaaaaaaaaaaaa,
];

fn rapid(key: Key, seed: u64) -> u64 {
    rapid_words(&key, seed)
}

/// RapidhashNano of the bytes of `words`, least byte first
fn rapid_words(words: &[u64], seed: u64) -> u64 {
    let mut seed = seed ^ fold(seed ^ RAPID[2], RAPID[1]);
    let (a, b, left) = match words {
        [] => (0, 0, 0),
        [word] => (*word, *word, 8),
        [a, b] => (*a, *b, 16),
        [.., a, b] => {
            let mut rest = words;
            if rest.len() > 6 {
                let (mut second, mut third) = (seed, seed);
                while rest.len() > 6 {
                    seed = fold(rest[0] ^ RAPID[0], rest[1] ^ seed);
                    second = fold(rest[2] ^ RAPID[1], rest[3] ^ second);
                    third = fold(rest[4] ^ RAPID[2], rest[5] ^ third);
                    rest = &rest[6..];
                }
                seed ^= second ^ third;
            }
            if rest.len() > 2 {
                seed = fold(rest[0] ^ RAPID[2], rest[1] ^ seed);
            }
            if rest.len() > 4 {
                seed = fold(rest[2] ^ RAPID[2], rest[3] ^ seed);
            }
            let left = 8 * rest.len() as u64;
            (*a ^ left, *b, left)
        }
    };
    if (1..=2).contains(&words.len()) {
        seed ^= left;
    }
    let (low, high) = mum(a ^ RAPID[1], b ^ seed);
    fold(low ^ RAPID[7], high ^ RAPID[1] ^ left)
}

/// RapidhashNano with seed 0x5eed of 0 to 13 words, word `i` being `i + 1` times `GOLDEN`:
/// from the C code
const OF_WORDS: [u64; 14] = [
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

/// the first four words of its secret
const XXH3: [u64; 4] = [
    0xbe4ba423396cfeb8,
    0x1cad21f72c81017c,
    0xdb979083e96dd4de,
    0x1f67b3b7a4a44072,
];

/// XXH3-64 of 24 bytes: of the first 16 and of the last 16
fn xxh3([a, b, c]: Key, seed: u64) -> u64 {
    let part = |low: u64, high: u64, secret: [u64; 2]| {
        let (add, sub) = (secret[0].wrapping_add(seed), secret[1].wrapping_sub(seed));
        fold(low ^ add, high ^ sub)
    };
    let mut hash = 24u64
        .wrapping_mul(0x9e37_79b1_85eb_ca87)
        .wrapping_add(part(a, b, [XXH3[0], XXH3[1]]))
        .wrapping_add(part(b, c, [XXH3[2], XXH3[3]]));
    hash ^= hash >> 37;
    hash = hash.wrapping_mul(0x1656_6791_9e37_79f9);
    hash ^ (hash >> 32)
}

/// two products and no more: about the least a mixer of this kind can cost for three
/// words. not a published hash
fn two_folds([a, b, c]: Key, salt: u64) -> u64 {
    fold(fold(a ^ salt, b ^ GOLDEN) ^ c, RAPID[1])
}

type Mixer = fn(Key, u64) -> u64;
const MIXERS: [(&str, Mixer); 4] = [
    ("nested splitmix64", nested),
    ("rapidhash nano", rapid),
    ("xxh3-64", xxh3),
    ("two folds", two_folds),
];

fn below(hash: u64, count: u64) -> u64 {
    ((u128::from(hash) * u128::from(count)) >> 64) as u64
}

/// nanoseconds a call: the fastest of five runs of `calls`
fn timed(calls: u64, mut run: impl FnMut() -> u64) -> f64 {
    let fastest = (0..5).map(|_| {
        let start = Instant::now();
        black_box(run());
        start.elapsed().as_nanos() as f64
    });
    fastest.fold(f64::MAX, f64::min) / calls as f64
}

/// each hash feeds the next, then each on its own
fn speed(mix: Mixer) -> (f64, f64) {
    const CALLS: u64 = 1 << 25;
    let salt = black_box(0x5eed);
    let chained = timed(CALLS, || {
        (0..CALLS).fold(1, |last, key| mix([last, key, key], salt))
    });
    let apart = timed(CALLS, || {
        (0..CALLS).fold(0, |sum, key| {
            sum ^ mix([key, key.wrapping_mul(GOLDEN), !key], salt)
        })
    });
    (chained, apart)
}

/// keys as a switch sees them: hosts of 64 switches with 32 ports each, 32 receivers, and
/// entropy values from a small range
fn packets(seed: u64) -> impl Iterator<Item = Key> {
    let entropies = [1u64, 16, 256][(seed % 3) as usize];
    let address = |switch: u64, port: u64| switch << 32 | port;
    (0..1u64 << 16).map(move |index| {
        let from = address(index % 64, (index / 64) % 32);
        let to = (index / 2_048) % 32;
        [from, address(to / 4, to % 4), index % entropies]
    })
}

/// how many standard deviations the chi-square of `counts` is above what chance gives,
/// by the approximation of Wilson and Hilferty. chance stays below 3 or so
fn spread(counters: &[u64]) -> f64 {
    let total: u64 = counters.iter().sum();
    let expected = total as f64 / counters.len() as f64;
    let square = |count: &u64| (*count as f64 - expected).powi(2) / expected;
    let freedom = (counters.len() - 1) as f64;
    let chi = counters.iter().map(square).sum::<f64>() / freedom;
    let spread = 2.0 / (9.0 * freedom);
    (chi.cbrt() - (1.0 - spread)) / spread.sqrt()
}

/// worst of: paths among 2 to 128 for structured keys, and two switches in a row with
/// different salts choosing among 8 each, which must not agree more than chance
fn quality(mix: Mixer) -> (f64, f64) {
    let (mut alone, mut together) = (f64::MIN, f64::MIN);
    for seed in 0..6 {
        let salts = [splitmix(seed + 1), splitmix(seed + 101)];
        for count in [2, 3, 5, 8, 12, 16, 32, 64, 96, 128] {
            let mut counters = vec![0; count as usize];
            for key in packets(seed) {
                counters[below(mix(key, salts[0]), count) as usize] += 1;
            }
            alone = alone.max(spread(&counters));
        }
        let mut pairs = vec![0; 64];
        for key in packets(seed) {
            let (first, second) = (mix(key, salts[0]), mix(key, salts[1]));
            pairs[(below(first, 8) * 8 + below(second, 8)) as usize] += 1;
        }
        together = together.max(spread(&pairs));
    }
    (alone, together)
}

/// how far from one half the chance is that an output bit changes when one input bit does
fn avalanche(mix: Mixer) -> f64 {
    const KEYS: u64 = 1 << 12;
    let mut flips = [[0u32; 64]; 192];
    for key in 0..KEYS {
        let key = [splitmix(key), splitmix(key ^ GOLDEN), splitmix(!key)];
        let hash = mix(key, 0x5eed);
        for (bit, flips) in flips.iter_mut().enumerate() {
            let mut other = key;
            other[bit / 64] ^= 1 << (bit % 64);
            let changed = hash ^ mix(other, 0x5eed);
            (flips.iter_mut().enumerate())
                .for_each(|(out, flips)| *flips += (changed >> out & 1) as u32);
        }
    }
    let bias = |count: &u32| (f64::from(*count) / KEYS as f64 - 0.5).abs();
    flips.iter().flatten().map(bias).fold(0.0, f64::max)
}

fn main() {
    for (key, seed, rapid_out, xxh3_out) in REFERENCE {
        assert_eq!(rapid(key, seed), rapid_out, "rapidhash nano");
        assert_eq!(xxh3(key, seed), xxh3_out, "xxh3-64");
    }
    let words: Vec<u64> = (1..=13)
        .map(|word: u64| word.wrapping_mul(GOLDEN))
        .collect();
    for (count, out) in OF_WORDS.iter().enumerate() {
        assert_eq!(rapid_words(&words[..count], 0x5eed), *out, "{count} words");
    }
    println!("a next hop among equals, from two addresses, an entropy value and a salt");
    println!(
        "{:>26} {:>10} {:>8} {:>10} {:>10} {:>10}",
        "", "ns chained", "ns apart", "alone", "in a row", "avalanche"
    );
    for (name, mix) in MIXERS {
        let ((chained, apart), (alone, together)) = (speed(mix), quality(mix));
        let bias = avalanche(mix);
        println!(
            "{name:>26} {chained:>10.2} {apart:>8.2} {alone:>10.2} {together:>10.2} {bias:>10.3}"
        );
    }

    const EVENTS: u64 = 1 << 23;
    println!("\nan event of ten words added to a checksum, ns");
    let event = |event: u64| -> [u64; 10] { std::array::from_fn(|word| event ^ word as u64) };
    let steps = timed(EVENTS, || {
        (0..EVENTS).fold(0, |chain: u64, at| {
            let step = |chain: u64, word: &u64| splitmix(chain.wrapping_add(GOLDEN) ^ word);
            black_box(event(at)).iter().fold(chain, step)
        })
    });
    println!("{:>26} {steps:>10.2}", "a splitmix64 step a word");
    let whole = timed(EVENTS, || {
        (0..EVENTS).fold(0, |chain, at| rapid_words(&black_box(event(at)), chain))
    });
    println!("{:>26} {whole:>10.2}", "rapidhash nano of all");

    const WORDS: u64 = 1 << 26;
    println!("\nthe next number of a stream, ns");
    let next = timed(WORDS, || {
        let mut state = 1u64;
        (0..WORDS).fold(0, |sum, _| {
            state = state.wrapping_add(GOLDEN);
            sum ^ splitmix(state)
        })
    });
    println!("{:>26} {next:>10.2}", "splitmix64");
    let next = timed(WORDS, || {
        let mut state = 1u64;
        (0..WORDS).fold(0, |sum, _| {
            state = state.wrapping_add(RAPID[0]);
            sum ^ fold(state, state ^ RAPID[1])
        })
    });
    println!("{:>26} {next:>10.2}", "one fold of a counter");
}
