use std::error::Error;
use std::fmt;

/// where the text of a file cannot be read
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FormatError {
    /// from 1. none if the file as a whole is wrong
    pub line: Option<usize>,
    /// what is wrong or missing
    pub word: String,
}

impl FormatError {
    /// `line` from 0
    pub(super) fn at(line: usize, word: &str) -> FormatError {
        FormatError {
            line: Some(line + 1),
            word: word.to_owned(),
        }
    }

    pub(super) fn whole(word: &str) -> FormatError {
        FormatError {
            line: None,
            word: word.to_owned(),
        }
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.word),
            None => write!(f, "{}", self.word),
        }
    }
}

impl Error for FormatError {}
