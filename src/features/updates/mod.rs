//! Which release of Quayra is newer, and which file of it may be installed.

const DOWNLOADS: &str = "https://github.com/mcilhm/quayra/releases/download";
const PAGES: &str = "https://github.com/mcilhm/quayra/releases/tag";
/// Asked for the newest release. Drafts and test versions are never the latest one.
pub const LATEST: &str = "https://api.github.com/repos/mcilhm/quayra/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The setup program.
    pub url: String,
    pub size: u64,
    /// SHA-256 of the setup program, as 64 lowercase hexadecimal digits.
    pub hash: String,
}

/// A file of a release, as GitHub describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest: String,
}

/// "1.2.3" as numbers. `None` for anything else, such as a test version.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| {
        let is_number = !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit());
        is_number.then(|| part.parse().ok()).flatten()
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

pub fn is_newer(version: &str, than: &str) -> bool {
    match (numbers(version), numbers(than)) {
        (Some(version), Some(than)) => version > than,
        _ => false,
    }
}

/// The page that says what is new in a version.
pub fn page_of(version: &str) -> String {
    format!("{PAGES}/v{version}")
}

impl Release {
    /// Picks the setup program. What gets installed has to be the expected file of Quayra's own
    /// repository, and has to come with its SHA-256.
    pub fn from_answer(tag: &str, assets: &[Asset]) -> Option<Self> {
        let version = tag.strip_prefix('v')?;
        numbers(version)?;
        let name = format!("Quayra-Setup-{version}.exe");
        let asset = assets.iter().find(|asset| asset.name == name)?;
        let hash = asset.digest.strip_prefix("sha256:")?.to_ascii_lowercase();
        let is_hash = hash.len() == 64 && hash.bytes().all(|digit| digit.is_ascii_hexdigit());
        let is_own = asset.url == format!("{DOWNLOADS}/{tag}/{name}");
        (is_hash && is_own && asset.size > 0).then(|| Self {
            version: version.to_string(),
            url: asset.url.clone(),
            size: asset.size,
            hash,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers_and_odd_ones_never_win() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.4.0", "0.4.0"));
        assert!(!is_newer("0.3.9", "0.4.0"));
        for odd in [
            "",
            "1.0",
            "1.0.0.0",
            "1.0.0-beta",
            "1.0.+1",
            "v1.0.0",
            "a.b.c",
        ] {
            assert!(!is_newer(odd, "0.1.0"), "{odd}");
        }
    }

    #[test]
    fn only_the_setup_of_this_repository_with_a_hash_is_accepted() {
        let good = Asset {
            name: "Quayra-Setup-0.5.0.exe".into(),
            url: format!("{DOWNLOADS}/v0.5.0/Quayra-Setup-0.5.0.exe"),
            size: 35_000_000,
            digest: format!("sha256:{}", "Ab".repeat(32)),
        };
        let license = Asset {
            name: "LICENSE".into(),
            ..good.clone()
        };
        let release = Release::from_answer("v0.5.0", &[license.clone(), good.clone()]).unwrap();
        assert_eq!(release.version, "0.5.0");
        assert_eq!(release.hash, "ab".repeat(32));

        assert_eq!(Release::from_answer("v0.5.0", &[license]), None);
        // The file belongs to another version than the tag.
        assert_eq!(
            Release::from_answer("v0.6.0", std::slice::from_ref(&good)),
            None
        );
        assert_eq!(
            Release::from_answer("latest", std::slice::from_ref(&good)),
            None
        );
        let elsewhere = "https://github.com/mcilhm/quayra.evil/Quayra-Setup-0.5.0.exe";
        for bad in [
            Asset {
                url: elsewhere.into(),
                ..good.clone()
            },
            Asset {
                digest: String::new(),
                ..good.clone()
            },
            Asset {
                digest: "sha256:1234".into(),
                ..good.clone()
            },
            Asset {
                digest: format!("sha256:{}", "zz".repeat(32)),
                ..good.clone()
            },
            Asset {
                size: 0,
                ..good.clone()
            },
        ] {
            assert_eq!(
                Release::from_answer("v0.5.0", &[bad.clone()]),
                None,
                "{bad:?}"
            );
        }
    }
}
