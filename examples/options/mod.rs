//! arguments of the examples: numbers in order, or options such as `load=50` after what else a
//! command takes. what a command does not know is an error, not something to run without

// no example uses all of it
#![allow(dead_code)]

use std::error::Error;

type Fail = Box<dyn Error>;

/// `words` in order, with a default for each that is left out at the end
pub fn numbers<W: AsRef<str>, const N: usize>(
    words: &[W],
    defaults: [u64; N],
) -> Result<[u64; N], Fail> {
    if words.len() > N {
        return Err(format!("{} arguments, and it takes {N}", words.len()).into());
    }
    let mut numbers = defaults;
    for (number, word) in numbers.iter_mut().zip(words) {
        let word = word.as_ref();
        *number = word.parse().map_err(|error| format!("{word}: {error}"))?;
    }
    Ok(numbers)
}

pub struct Options {
    /// that a command knows, apart by blanks
    names: &'static str,
    given: Vec<(String, String)>,
}

impl Options {
    /// `words` as options with `names`, which are apart by blanks
    pub fn new<W: AsRef<str>>(words: &[W], names: &'static str) -> Result<Options, Fail> {
        let known = |name: &str| names.split(' ').any(|known| known == name);
        let option = |word: &W| {
            let word = word.as_ref();
            match word.split_once('=') {
                Some((name, value)) if known(name) => Ok((name.to_owned(), value.to_owned())),
                _ => Err(format!("{word}: not one of {}=", names.replace(' ', "=, "))),
            }
        };
        let given = words.iter().map(option).collect::<Result<Vec<_>, _>>()?;
        for (at, (name, _)) in given.iter().enumerate() {
            if given[..at].iter().any(|(before, _)| before == name) {
                return Err(format!("{name}= is given twice").into());
            }
        }
        Ok(Options { names, given })
    }

    pub fn word(&self, name: &str) -> Option<&str> {
        assert!(self.names.split(' ').any(|known| known == name), "{name}");
        let mut given = self.given.iter();
        given.find_map(|(known, value)| (known == name).then_some(value.as_str()))
    }

    pub fn number(&self, name: &str, default: u64) -> Result<u64, Fail> {
        let number = |value: &str| {
            value
                .parse()
                .map_err(|error| format!("{name}={value}: {error}"))
        };
        Ok(self.word(name).map_or(Ok(default), number)?)
    }
}
