//! options of the examples: words such as `load=50`, after what else a command takes

// no example uses all of it
#![allow(dead_code)]

use std::error::Error;

type Fail = Box<dyn Error>;

pub struct Options {
    /// that a command knows, apart by blanks
    names: &'static str,
    given: Vec<(String, String)>,
}

impl Options {
    /// `words` as options with `names`, which are apart by blanks. an error for any other, as
    /// one that is misspelled would leave the default without a word
    pub fn new<W: AsRef<str>>(words: &[W], names: &'static str) -> Result<Options, Fail> {
        let known = |name: &str| names.split(' ').any(|known| known == name);
        let option = |word: &W| {
            let word = word.as_ref();
            match word.split_once('=') {
                Some((name, value)) if known(name) => Ok((name.to_owned(), value.to_owned())),
                _ => Err(format!("{word}: not one of {}=", names.replace(' ', "=, "))),
            }
        };
        let given = words.iter().map(option).collect::<Result<_, _>>()?;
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
