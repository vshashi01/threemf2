//! Limits on how much a package reader unpacks from the archive.

use std::io::Read;

use crate::package::Error;

/// The most bytes a package reader unpacks from the archive.
///
/// A ZIP entry can unpack to far more than its compressed size (a "zip bomb"), so the readers
/// count the bytes they actually unpack, not the sizes the archive claims, and return
/// [`Error::ReadLimitExceeded`] once a limit is passed.
///
/// - [`ThreemfPackage`](crate::package::ThreemfPackage) applies both limits: `max_part_size` to
///   each file it reads and `max_package_size` to all of them together.
/// - [`ThreemfPackageLazyReader`](crate::package::ThreemfPackageLazyReader) applies
///   `max_part_size` to each file it reads and `max_package_size` to everything it keeps: what it
///   reads when opening the package and each file it keeps afterwards. Reads it does not keep only
///   count against `max_part_size`.
///
/// The defaults allow 1 GiB per file and 4 GiB per package. Lower them when reading files you do
/// not trust, for example uploads on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadLimits {
    max_part_size: u64,
    max_package_size: u64,
}

impl ReadLimits {
    /// No limits: every file is read whole, whatever its size.
    pub const UNLIMITED: Self = Self::new(u64::MAX, u64::MAX);

    /// Limits of `max_part_size` bytes unpacked from one file of the archive and
    /// `max_package_size` bytes from all files together.
    ///
    /// A file is never allowed more than the whole package, so a `max_part_size` above
    /// `max_package_size` is lowered to it.
    pub const fn new(max_part_size: u64, max_package_size: u64) -> Self {
        let max_part_size = if max_part_size < max_package_size {
            max_part_size
        } else {
            max_package_size
        };
        Self {
            max_part_size,
            max_package_size,
        }
    }

    /// The most bytes unpacked from one file of the archive.
    pub const fn max_part_size(&self) -> u64 {
        self.max_part_size
    }

    /// The most bytes unpacked from all files of the archive together.
    pub const fn max_package_size(&self) -> u64 {
        self.max_package_size
    }
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self::new(1 << 30, 4 << 30)
    }
}

/// The most bytes reserved before reading a file. The size the archive claims for a file is not
/// checked against its data, so a larger claim only grows the buffer as the bytes arrive.
const MAX_INITIAL_CAPACITY: u64 = 1 << 20;

/// The bytes still allowed while reading a package.
pub(crate) struct ReadBudget {
    max_part_size: u64,
    package_left: u64,
}

impl ReadBudget {
    /// A budget for both limits, for reading a whole package.
    pub(crate) fn new(limits: ReadLimits) -> Self {
        Self {
            max_part_size: limits.max_part_size,
            package_left: limits.max_package_size,
        }
    }

    /// A budget for the part limit only, for reading one file.
    pub(crate) fn per_part(limits: ReadLimits) -> Self {
        Self {
            max_part_size: limits.max_part_size,
            package_left: u64::MAX,
        }
    }

    /// A budget for the part limit and the `package_left` bytes still allowed for the package.
    pub(crate) fn with_package_left(limits: ReadLimits, package_left: u64) -> Self {
        Self {
            max_part_size: limits.max_part_size,
            package_left,
        }
    }

    /// The bytes still allowed for the package.
    pub(crate) fn package_left(&self) -> u64 {
        self.package_left
    }

    /// Reads the whole file `name`, failing once a limit is passed.
    ///
    /// `size_hint` is the size the archive claims; it only sets the first allocation, capped at
    /// the limit and at [MAX_INITIAL_CAPACITY].
    pub(crate) fn read_bytes(
        &mut self,
        file: impl Read,
        name: &str,
        size_hint: u64,
    ) -> Result<Vec<u8>, Error> {
        let limit = self.max_part_size.min(self.package_left);
        let mut bytes = Vec::with_capacity(size_hint.min(limit).min(MAX_INITIAL_CAPACITY) as usize);
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        let read = bytes.len() as u64;
        if read > limit {
            let (what, limit) = if self.max_part_size < self.package_left {
                ("file", self.max_part_size)
            } else {
                ("package", self.package_left)
            };
            return Err(Error::ReadLimitExceeded(format!(
                "reading {name} passes the {what} limit of {limit} bytes"
            )));
        }
        self.package_left -= read;
        Ok(bytes)
    }

    /// Reads the whole file `name` as UTF-8 text, failing once a limit is passed.
    pub(crate) fn read_string(
        &mut self,
        file: impl Read,
        name: &str,
        size_hint: u64,
    ) -> Result<String, Error> {
        let bytes = self.read_bytes(file, name, size_hint)?;
        String::from_utf8(bytes).map_err(|_| {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{name} is not valid UTF-8"),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn reads_up_to_the_part_limit() {
        let mut budget = ReadBudget::new(ReadLimits::new(4, 100));
        assert_eq!(budget.read_bytes(&b"abcd"[..], "a", 4).unwrap(), b"abcd");
        assert_eq!(budget.package_left, 96);
    }

    #[test]
    fn fails_past_the_part_limit() {
        let mut budget = ReadBudget::new(ReadLimits::new(4, 100));
        let err = budget
            .read_bytes(&b"abcde"[..], "/3D/a.model", 4)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Read limit exceeded: reading /3D/a.model passes the file limit of 4 bytes"
        );
    }

    #[test]
    fn fails_past_the_package_limit() {
        let mut budget = ReadBudget::new(ReadLimits::new(10, 12));
        budget.read_bytes(&b"abcdefgh"[..], "a", 0).unwrap();
        let err = budget.read_bytes(&b"abcde"[..], "b", 0).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Read limit exceeded: reading b passes the package limit of 4 bytes"
        );
    }

    #[test]
    fn counts_unpacked_bytes_not_the_claimed_size() {
        let mut budget = ReadBudget::new(ReadLimits::new(1 << 20, u64::MAX));
        let bomb = std::io::repeat(b'a').take(10 << 20);
        assert!(matches!(
            budget.read_bytes(bomb, "bomb", 10),
            Err(Error::ReadLimitExceeded(_))
        ));
    }

    #[test]
    fn a_false_size_claim_reserves_little() {
        // Reserving the claimed size would abort the process.
        let mut budget = ReadBudget::new(ReadLimits::UNLIMITED);
        let bytes = budget.read_bytes(&b"abcd"[..], "a", u64::MAX).unwrap();
        assert_eq!(bytes, b"abcd");
        assert!(bytes.capacity() <= MAX_INITIAL_CAPACITY as usize);
    }

    #[test]
    fn per_part_budget_ignores_the_package_limit() {
        let mut budget = ReadBudget::per_part(ReadLimits::new(8, 8));
        budget.read_bytes(&b"abcdefgh"[..], "a", 8).unwrap();
        budget.read_bytes(&b"abcdefgh"[..], "b", 8).unwrap();
    }

    #[test]
    fn the_part_limit_never_passes_the_package_limit() {
        let limits = ReadLimits::new(100, 10);
        assert_eq!(limits.max_part_size(), 10);
        assert_eq!(limits.max_package_size(), 10);
        assert_eq!(ReadLimits::new(4, 10).max_part_size(), 4);
    }

    #[test]
    fn unlimited_reads_everything() {
        let mut budget = ReadBudget::new(ReadLimits::UNLIMITED);
        assert_eq!(budget.read_string(&b"<a/>"[..], "a", 4).unwrap(), "<a/>");
    }

    #[test]
    fn rejects_text_that_is_not_utf8() {
        let mut budget = ReadBudget::new(ReadLimits::default());
        assert!(matches!(
            budget.read_string(&[0xff, 0xfe][..], "a", 2),
            Err(Error::Io(_))
        ));
    }
}
