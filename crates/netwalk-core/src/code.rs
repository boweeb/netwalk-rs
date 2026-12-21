//! Puzzle codes: the rules, seed, and generator version that identify a puzzle.
//!
//! A code packs 15 bytes: the code format, the generator version, the width
//! and height, a byte of rule flags, the seed in little-endian order, and a
//! 16-bit checksum of the rest. In Crockford base32 that is exactly 24
//! characters, shown in groups of four. The alphabet leaves out letters that
//! are easily confused, and the checksum catches typing mistakes.

use crate::generator::{GENERATOR_VERSION, GenerateError, Limits, Puzzle, generate};
use crate::level::{LevelRules, ServerPlacement, SizeOutOfRange};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use crc::{CRC_16_IBM_3740, Crc};
use data_encoding::{Encoding, Specification};

/// The layout of the 15 bytes. A different layout needs a different number.
pub const FORMAT_VERSION: u8 = 1;

const BYTES: usize = 15;
const CHARACTERS: usize = 24;
const ALPHABET: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

const WRAP: u8 = 1 << 0;
const FOUR_WAY_TILES: u8 = 1 << 1;
const FOUR_WAY_SERVER: u8 = 1 << 2;
const UNIQUE: u8 = 1 << 3;
const EMPTY_CELLS: u8 = 1 << 4;
const RANDOM_SERVER: u8 = 1 << 5;
const KNOWN_FLAGS: u8 =
    WRAP | FOUR_WAY_TILES | FOUR_WAY_SERVER | UNIQUE | EMPTY_CELLS | RANDOM_SERVER;

/// What identifies a puzzle: the level rules, a seed, and the generator that
/// turned them into a board.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PuzzleCode {
    rules: LevelRules,
    seed: u64,
    generator: u8,
}

/// Why text is not a puzzle code. The checksum is checked before anything it
/// protects is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeError {
    /// A code has 24 characters, not counting spaces and hyphens.
    WrongLength(usize),
    /// A character that is not in the alphabet, nor a look-alike for one.
    InvalidCharacter(char),
    /// The checksum does not match, so something was mistyped.
    Checksum,
    /// The code was made with a layout this program does not know.
    UnsupportedFormat(u8),
    /// A flag bit that no rule uses is set.
    UnknownFlags(u8),
    /// The size is outside what a board may be.
    Size(SizeOutOfRange),
}

impl fmt::Display for CodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodeError::WrongLength(found) => write!(
                f,
                "a puzzle code has {CHARACTERS} characters, not counting spaces and hyphens, but this has {found}"
            ),
            CodeError::InvalidCharacter(c) => write!(
                f,
                "{c:?} is not in a puzzle code; codes use the digits and the letters except I, L, O, and U"
            ),
            CodeError::Checksum => {
                write!(
                    f,
                    "the checksum does not match, so the code has a typing mistake"
                )
            }
            CodeError::UnsupportedFormat(version) => write!(
                f,
                "the code uses format {version}, but this program reads format {FORMAT_VERSION}"
            ),
            CodeError::UnknownFlags(flags) => {
                write!(f, "the code sets unknown rule flags {flags:#010b}")
            }
            CodeError::Size(error) => write!(f, "the code is not valid: {error}"),
        }
    }
}

impl core::error::Error for CodeError {}

/// Why a code could not be made into a puzzle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeGenerateError {
    /// The code is from another generator version. Its puzzle cannot be
    /// reproduced, because that would need the old generator and solver.
    OtherGenerator {
        /// The version in the code.
        code: u8,
        /// The version of this program.
        current: u8,
    },
    /// Generation ran out of attempts.
    Failed(GenerateError),
}

impl fmt::Display for CodeGenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodeGenerateError::OtherGenerator { code, current } => write!(
                f,
                "this code was made by generator version {code}, but this program has version {current}, so it cannot make that puzzle again"
            ),
            CodeGenerateError::Failed(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for CodeGenerateError {}

fn encoding() -> Option<Encoding> {
    let mut spec = Specification::new();
    spec.symbols.push_str(ALPHABET);
    spec.encoding().ok()
}

fn checksum(bytes: &[u8]) -> u16 {
    Crc::<u16>::new(&CRC_16_IBM_3740).checksum(bytes)
}

/// Maps what a person types to the alphabet: lowercase becomes uppercase, and
/// the letters that look like digits take their value.
const fn normalize(c: char) -> char {
    match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        other => other,
    }
}

impl LevelRules {
    /// The rules as a puzzle code holds them: width, height, and one flag per
    /// yes-or-no rule. Equal rules, and only those, pack the same.
    #[must_use]
    pub fn packed(&self) -> [u8; 3] {
        let flags = [
            (self.wraps(), WRAP),
            (self.four_way_tiles(), FOUR_WAY_TILES),
            (self.four_way_server(), FOUR_WAY_SERVER),
            (self.unique(), UNIQUE),
            (self.empty_cells(), EMPTY_CELLS),
            (self.server() == ServerPlacement::Random, RANDOM_SERVER),
        ]
        .iter()
        .fold(0, |bits, &(on, flag)| if on { bits | flag } else { bits });
        // Sizes are at most 64, so they fit in a byte.
        let byte = |cells: usize| u8::try_from(cells).unwrap_or(u8::MAX);
        [byte(self.width()), byte(self.height()), flags]
    }
}

impl PuzzleCode {
    /// A code for the current generator.
    #[must_use]
    pub const fn new(rules: LevelRules, seed: u64) -> PuzzleCode {
        PuzzleCode {
            rules,
            seed,
            generator: GENERATOR_VERSION,
        }
    }

    /// A code as another generator version would have written it.
    #[must_use]
    pub const fn with_generator(mut self, generator: u8) -> PuzzleCode {
        self.generator = generator;
        self
    }

    /// The generation rules.
    #[must_use]
    pub const fn rules(&self) -> &LevelRules {
        &self.rules
    }

    /// The seed that belongs to this one puzzle.
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// The version of the generator that makes this puzzle.
    #[must_use]
    pub const fn generator(&self) -> u8 {
        self.generator
    }

    /// Whether this program can make the puzzle again.
    #[must_use]
    pub const fn is_current(&self) -> bool {
        self.generator == GENERATOR_VERSION
    }

    /// Reads a code as people type it: any case, with or without spaces and
    /// hyphens, and with `O` for zero and `I` or `L` for one.
    ///
    /// A code from another generator version reads fine. Only
    /// [`PuzzleCode::generate`] refuses it.
    ///
    /// # Errors
    ///
    /// Fails with the first problem found, in the order: length, character,
    /// checksum, format, flags, size.
    pub fn parse(text: &str) -> Result<PuzzleCode, CodeError> {
        let typed: Vec<char> = text.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
        if typed.len() != CHARACTERS {
            return Err(CodeError::WrongLength(typed.len()));
        }
        let mut symbols = String::new();
        for c in typed {
            let normal = normalize(c);
            if !ALPHABET.contains(normal) {
                return Err(CodeError::InvalidCharacter(c));
            }
            symbols.push(normal);
        }
        // The alphabet and length were checked above, so decoding cannot fail.
        let bytes = encoding()
            .and_then(|encoding| encoding.decode(symbols.as_bytes()).ok())
            .filter(|bytes| bytes.len() == BYTES)
            .ok_or(CodeError::WrongLength(symbols.len()))?;
        let (body, sum) = bytes.split_at(BYTES - 2);
        if checksum(body) != u16::from_be_bytes([sum[0], sum[1]]) {
            return Err(CodeError::Checksum);
        }
        let [format, generator, width, height, flags, seed @ ..] = body else {
            return Err(CodeError::WrongLength(symbols.len()));
        };
        if *format != FORMAT_VERSION {
            return Err(CodeError::UnsupportedFormat(*format));
        }
        if flags & !KNOWN_FLAGS != 0 {
            return Err(CodeError::UnknownFlags(flags & !KNOWN_FLAGS));
        }
        let seed = seed.try_into().map_or_default(u64::from_le_bytes);
        let has = |flag: u8| flags & flag != 0;
        let rules = LevelRules::new(usize::from(*width), usize::from(*height))
            .map_err(CodeError::Size)?
            .with_wrap(has(WRAP))
            .with_four_way_tiles(has(FOUR_WAY_TILES))
            .with_four_way_server(has(FOUR_WAY_SERVER))
            .with_unique(has(UNIQUE))
            .with_empty_cells(has(EMPTY_CELLS))
            .with_server(if has(RANDOM_SERVER) {
                ServerPlacement::Random
            } else {
                ServerPlacement::Centered
            });
        Ok(PuzzleCode {
            rules,
            seed,
            generator: *generator,
        })
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(BYTES);
        bytes.push(FORMAT_VERSION);
        bytes.push(self.generator);
        bytes.extend_from_slice(&self.rules.packed());
        bytes.extend_from_slice(&self.seed.to_le_bytes());
        bytes.extend_from_slice(&checksum(&bytes).to_be_bytes());
        bytes
    }

    /// Makes the puzzle this code names.
    ///
    /// # Errors
    ///
    /// Refuses a code from another generator version, and reports failure when
    /// generation runs out of attempts.
    pub fn generate(&self, limits: &Limits) -> Result<Puzzle, CodeGenerateError> {
        if !self.is_current() {
            return Err(CodeGenerateError::OtherGenerator {
                code: self.generator,
                current: GENERATOR_VERSION,
            });
        }
        generate(&self.rules, self.seed, limits).map_err(CodeGenerateError::Failed)
    }
}

impl fmt::Display for PuzzleCode {
    /// The code in groups of four characters, separated by hyphens.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = encoding().map_or_default(|encoding| encoding.encode(&self.bytes()));
        for (index, group) in text.as_bytes().chunks(4).enumerate() {
            if index > 0 {
                f.write_str("-")?;
            }
            f.write_str(core::str::from_utf8(group).unwrap_or_default())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use proptest::prelude::{Strategy, any};
    use proptest::{prop_assert, prop_assert_eq, proptest};

    fn rules() -> LevelRules {
        LevelRules::new(10, 9)
            .unwrap()
            .with_wrap(true)
            .with_four_way_tiles(false)
            .with_server(ServerPlacement::Random)
    }

    fn arb_code() -> impl Strategy<Value = PuzzleCode> {
        (
            3usize..=64,
            3usize..=64,
            any::<[bool; 6]>(),
            any::<u64>(),
            any::<u8>(),
        )
            .prop_map(|(w, h, flags, seed, generator)| {
                let rules = LevelRules::new(w, h)
                    .unwrap()
                    .with_wrap(flags[0])
                    .with_four_way_tiles(flags[1])
                    .with_four_way_server(flags[2])
                    .with_unique(flags[3])
                    .with_empty_cells(flags[4])
                    .with_server(if flags[5] {
                        ServerPlacement::Random
                    } else {
                        ServerPlacement::Centered
                    });
                PuzzleCode::new(rules, seed).with_generator(generator)
            })
    }

    #[test]
    fn a_code_is_twenty_four_characters_in_groups_of_four() {
        let text = PuzzleCode::new(rules(), 0x1234_5678_9ABC_DEF0).to_string();

        let groups: alloc::vec::Vec<&str> = text.split('-').collect();
        assert_eq!(groups.len(), 6);
        assert!(groups.iter().all(|group| group.len() == 4));
        assert!(text.chars().all(|c| c == '-' || ALPHABET.contains(c)));
    }

    #[test]
    fn the_layout_is_pinned() {
        // Format 1, generator 1, 10x9, wrap + unique + random server, and the
        // seed's bytes, followed by the CRC. Changing any of these changes
        // every code anyone has shared.
        let code = PuzzleCode::new(rules(), 0x0807_0605_0403_0201);
        let bytes = code.bytes();

        assert_eq!(bytes.len(), 15);
        assert_eq!(
            bytes[..13],
            [1, 1, 10, 9, 0b10_1101, 1, 2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(
            u16::from_be_bytes([bytes[13], bytes[14]]),
            checksum(&bytes[..13])
        );
        assert_eq!(
            checksum(b"123456789"),
            0x29B1,
            "CRC-16/IBM-3740 check value"
        );
    }

    #[test]
    fn decoding_accepts_lowercase_missing_separators_and_look_alikes() {
        let code = PuzzleCode::new(rules(), 99);
        let text = code.to_string();

        for variant in [
            text.to_lowercase(),
            text.replace('-', ""),
            text.replace('-', " "),
            text.replace('0', "O").replace('1', "l"),
            text.replace('0', "o").replace('1', "I"),
            alloc::format!("  {text}  "),
        ] {
            assert_eq!(PuzzleCode::parse(&variant), Ok(code), "{variant}");
        }
    }

    #[test]
    fn a_mistyped_character_fails_the_checksum() {
        let text = PuzzleCode::new(rules(), 99).to_string();
        let first = text.chars().next().unwrap();
        let other = if first == '2' { '3' } else { '2' };
        let mistyped = alloc::format!("{other}{}", &text[1..]);

        assert_eq!(PuzzleCode::parse(&mistyped), Err(CodeError::Checksum));
    }

    #[test]
    fn bad_text_gets_a_specific_message() {
        let text = PuzzleCode::new(rules(), 99).to_string();
        let cases = [
            (&text[..10], CodeError::WrongLength(8)),
            ("", CodeError::WrongLength(0)),
            (&alloc::format!("{text}0"), CodeError::WrongLength(25)),
            // Length is checked before characters.
            (&text.replacen('-', "U", 1), CodeError::WrongLength(25)),
            (
                &text
                    .replace('-', "")
                    .replacen('0', "u", 1)
                    .replacen('4', "u", 1),
                CodeError::InvalidCharacter('u'),
            ),
            (
                "ABCD-EFGH-JKMN-PQRS-TVWX-YZ0$",
                CodeError::InvalidCharacter('$'),
            ),
        ];
        for (input, expected) in cases {
            let error = PuzzleCode::parse(input).unwrap_err();
            assert_eq!(error, expected, "{input:?}");
            assert_ne!(error.to_string(), "");
        }
    }

    /// Writes bytes with a correct checksum, to reach errors behind it.
    fn forge(mut body: alloc::vec::Vec<u8>) -> String {
        body.extend_from_slice(&checksum(&body).to_be_bytes());
        encoding().unwrap().encode(&body)
    }

    #[test]
    fn rules_that_cannot_be_a_level_are_refused_with_their_reason() {
        let seed = [0; 8];
        let with = |format: u8, width: u8, flags: u8| {
            let mut body = alloc::vec![format, 1, width, 9, flags];
            body.extend_from_slice(&seed);
            forge(body)
        };

        assert_eq!(
            PuzzleCode::parse(&with(2, 10, 0)),
            Err(CodeError::UnsupportedFormat(2))
        );
        assert_eq!(
            PuzzleCode::parse(&with(1, 10, 0b100_0000)),
            Err(CodeError::UnknownFlags(0b100_0000))
        );
        assert!(matches!(
            PuzzleCode::parse(&with(1, 2, 0)),
            Err(CodeError::Size(_))
        ));
        assert!(matches!(
            PuzzleCode::parse(&with(1, 65, 0)),
            Err(CodeError::Size(_))
        ));
        assert!(PuzzleCode::parse(&with(1, 10, 0)).is_ok());
    }

    #[test]
    fn a_code_from_another_generator_reads_but_will_not_generate() {
        let old = PuzzleCode::new(rules(), 5).with_generator(GENERATOR_VERSION + 1);

        let read = PuzzleCode::parse(&old.to_string()).unwrap();

        assert_eq!(read, old);
        assert!(!read.is_current());
        let error = read.generate(&Limits::CURRENT).unwrap_err();
        assert_eq!(
            error,
            CodeGenerateError::OtherGenerator {
                code: GENERATOR_VERSION + 1,
                current: GENERATOR_VERSION
            }
        );
        let message = error.to_string();
        assert!(message.contains("generator version"), "{message}");
    }

    #[test]
    fn a_current_code_makes_the_puzzle_its_rules_and_seed_make() {
        let rules = LevelRules::new(6, 6).unwrap();
        let code = PuzzleCode::new(rules, 31);

        let from_code = code.generate(&Limits::CURRENT).unwrap();

        assert_eq!(from_code, generate(&rules, 31, &Limits::CURRENT).unwrap());
        assert_eq!(from_code.code(), &code);
    }

    proptest! {
        #[test]
        fn encoding_then_decoding_gives_the_same_rules_and_seed(code in arb_code()) {
            prop_assert_eq!(PuzzleCode::parse(&code.to_string()), Ok(code));
        }

        #[test]
        fn any_single_mistyped_character_is_caught(
            code in arb_code(),
            at in 0usize..24,
            replacement in 0usize..32,
        ) {
            let text: String = code.to_string().replace('-', "");
            let mut chars: alloc::vec::Vec<char> = text.chars().collect();
            let wrong = ALPHABET.chars().nth(replacement).unwrap();
            prop_assume_different(&mut chars, at, wrong);
            let mistyped: String = chars.into_iter().collect();

            prop_assert!(PuzzleCode::parse(&mistyped) != Ok(code));
        }

        #[test]
        fn arbitrary_text_never_panics(text in "\\PC{0,60}") {
            let _ = PuzzleCode::parse(&text);
        }
    }

    fn prop_assume_different(chars: &mut [char], at: usize, wrong: char) {
        chars[at] = if chars[at] == wrong {
            // Pick the next symbol of the alphabet instead.
            let index = ALPHABET.chars().position(|c| c == wrong).unwrap_or(0);
            ALPHABET.chars().nth((index + 1) % 32).unwrap_or('0')
        } else {
            wrong
        };
    }
}
